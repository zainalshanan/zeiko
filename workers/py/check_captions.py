#!/usr/bin/env python3
"""
Zeiko caption check (check_captions.py).

Looks at a finished render the way a viewer would and reports captions that
  - cover a face,
  - sit where TikTok, Reels and Shorts draw their own buttons and text,
  - are hard to read against the picture,
  - run into on-screen graphics,
  - don't match what is said, or when it is said.

Caption positions come from drawing the .ass file on its own, faces from YuNet, speech from
Parakeet. All local. Prints one JSON object to stdout; diagnostics go to stderr.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from difflib import SequenceMatcher
from pathlib import Path
from statistics import median

from check_eyeline import SIZE, detect_faces, open_model
from shot_sheets import find_bin, fmt_tc, probe_video, strip_win_prefix

KEY = (255, 0, 255)  # the flat colour captions are drawn on, so every other pixel is caption
MAX_FRAMES = 1500
FPS = 4.0
MIN_MS = 400  # shorter than this nobody notices
MERGE_MS = 600
FACE_COVER = 0.10  # share of the face under the caption: its lower edge touching the chin
FACE_MIN_H = 0.09  # smaller faces are background
GRAPHIC_COVER = 0.15
SIDE_BUTTONS = (0.45, 0.80)  # the like/comment/share column, as a fraction of the height
CONTRAST_FAIL, CONTRAST_WARN = 2.0, 3.0
CONTRAST_SAMPLES = 24
SPEECH_SEC = 180
LATE_MS = 350


def fit(width: int, height: int) -> tuple[int, int]:
    scale = SIZE / max(width, height)
    return max(2, round(width * scale / 2) * 2), max(2, round(height * scale / 2) * 2)


def raw_frames(cmd: list[str], w: int, h: int):
    import numpy as np

    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE)
    size = w * h * 3
    try:
        while True:
            buf = proc.stdout.read(size)
            if len(buf) < size:
                break
            yield np.frombuffer(buf, np.uint8).reshape(h, w, 3)
    finally:
        proc.stdout.close()
        proc.wait()


def ass_filter(ass: Path, fonts: str | None) -> str:
    def esc(p: str) -> str:
        return p.replace("\\", "/").replace(":", "\\:")

    out = f"ass='{esc(str(ass))}'"
    if fonts:
        out += f":fontsdir='{esc(strip_win_prefix(fonts))}'"
    return out


def caption_source(ass: Path, fonts: str | None, w: int, h: int, fps: float, dur: float) -> list[str]:
    color = "0x%02X%02X%02X" % KEY
    return ["-f", "lavfi", "-i", f"color=c={color}:s={w}x{h}:r={fps}:d={dur:.3f},format=rgb24,{ass_filter(ass, fonts)}"]


def caption_mask(frame):
    import numpy as np

    return np.abs(frame.astype(np.int16) - np.array(KEY, np.int16)).sum(axis=2) > 60


def box_of(mask):
    """[left, top, right, bottom] of the set pixels as fractions of the frame, or None."""
    import numpy as np

    rows, cols = np.flatnonzero(mask.any(axis=1)), np.flatnonzero(mask.any(axis=0))
    if not len(rows):
        return None
    h, w = mask.shape
    return [cols[0] / w, rows[0] / h, (cols[-1] + 1) / w, (rows[-1] + 1) / h]


def overlap(a, b) -> float:
    """Share of box b that box a covers."""
    w = min(a[2], b[2]) - max(a[0], b[0])
    h = min(a[3], b[3]) - max(a[1], b[1])
    area = (b[2] - b[0]) * (b[3] - b[1])
    return w * h / area if w > 0 and h > 0 and area > 0 else 0.0


def ranges_of(hits: list[tuple[int, float]], step_ms: float) -> list[dict]:
    """Join (ms, strength) samples into ranges long enough to notice."""
    out: list[dict] = []
    for ms, strength in hits:
        end = int(ms + step_ms)
        if out and ms - out[-1]["end_ms"] <= MERGE_MS:
            r = out[-1]
            r["end_ms"] = end
            if strength > r["_s"]:
                r.update(_s=strength, peak_ms=ms)
        else:
            out.append({"start_ms": ms, "end_ms": end, "peak_ms": ms, "_s": strength})
    return [r for r in out if r["end_ms"] - r["start_ms"] >= MIN_MS]


def luminance(rgb):
    import numpy as np

    c = rgb.astype(np.float32) / 255.0
    c = np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)
    return c @ np.array([0.2126, 0.7152, 0.0722], np.float32)


def grow(mask, px: int):
    out = mask.copy()
    for _ in range(px):
        g = out.copy()
        g[1:] |= out[:-1]
        g[:-1] |= out[1:]
        g[:, 1:] |= out[:, :-1]
        g[:, :-1] |= out[:, 1:]
        out = g
    return out


def letter_contrast(frame, drawn) -> float | None:
    """WCAG contrast between the caption's letters and what surrounds them (outline and box included)."""
    import numpy as np

    mask = caption_mask(drawn)
    if mask.sum() < 80:
        return None
    lum = luminance(drawn)
    letters = mask & (lum > max(0.35, float(np.percentile(lum[mask], 80)) * 0.85))
    around = grow(letters, 5) & ~grow(letters, 2)
    if letters.sum() < 40 or around.sum() < 40:
        return None
    real = luminance(frame)
    a, b = float(np.median(real[letters])), float(np.median(real[around]))
    return (max(a, b) + 0.05) / (min(a, b) + 0.05)


def graphic_masks(overlays: list[dict], w: int, h: int) -> list[tuple[int, int, object]]:
    """Where each overlay clip is opaque, at a moment when it has settled."""
    import numpy as np

    out = []
    for o in overlays[:40]:
        length = (o["end_ms"] - o["start_ms"]) / 1000
        proc = subprocess.run(
            [find_bin("ffmpeg"), "-v", "error", "-ss", f"{length * 0.6:.3f}", "-i", strip_win_prefix(o["path"]), "-frames:v", "1",
             "-vf", f"format=rgba,alphaextract,scale={w}:{h},format=gray", "-f", "rawvideo", "-"],
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        )
        if len(proc.stdout) == w * h:
            out.append((o["start_ms"], o["end_ms"], np.frombuffer(proc.stdout, np.uint8).reshape(h, w) > 90))
    return out


def look(ctx: dict, video: Path, ass: Path, meta: dict) -> dict:
    """Caption box and faces over the whole video, plus graphics the captions run into."""
    import numpy as np

    w, h = fit(meta["width"], meta["height"])
    dur = meta["duration_sec"]
    fps = min(FPS, max(0.5, MAX_FRAMES / max(dur, 1.0)))
    session = open_model()
    masks = graphic_masks(ctx.get("overlays", []), w, h)
    ff = [find_bin("ffmpeg"), "-v", "error"]
    tail = ["-an", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]
    picture = raw_frames([*ff, "-i", str(video), "-vf", f"fps={fps},scale={w}:{h}", *tail], w, h)
    captions = raw_frames([*ff, *caption_source(ass, ctx.get("fonts_dir"), w, h, fps, dur), *tail], w, h)
    step = 1000 / fps
    boxes, faces_at, graphics = [], [], []
    seen: tuple[float, list] = (-1e9, [])
    for i, (frame, drawn) in enumerate(zip(picture, captions)):
        ms = i * step
        mask = caption_mask(drawn)
        box = box_of(mask)
        boxes.append((int(ms), box))
        square = np.zeros((SIZE, SIZE, 3), np.uint8)
        square[:h, :w] = frame[:, :, ::-1]
        found = [
            [b[0] / w, b[1] / h, b[2] / w, b[3] / h]
            for _, b, _ in detect_faces(session, square.transpose(2, 0, 1)[None].astype(np.float32), 0.6)
            if (b[3] - b[1]) / h >= FACE_MIN_H
        ]
        if found:
            seen = (ms, found)
        # A caption can hide a face from the detector, so the last one seen counts for another second.
        faces_at.append(found or (seen[1] if ms - seen[0] <= 1000 else []))
        if box:
            for start, end, shape in masks:
                if start <= ms <= end and mask.any():
                    share = float((shape & mask).sum() / mask.sum())
                    if share >= GRAPHIC_COVER:
                        graphics.append((int(ms), share))
    return {"step": step, "boxes": boxes, "faces": faces_at, "graphics": graphics}


def check_contrast(ctx: dict, video: Path, ass: Path, meta: dict, boxes: list) -> list[tuple[int, float]]:
    """(ms, contrast) at moments spread over the captions, measured at full size."""
    shown = [ms for ms, b in boxes if b]
    if not shown:
        return []
    picks = sorted({shown[int(k * (len(shown) - 1) / max(1, CONTRAST_SAMPLES - 1))] for k in range(CONTRAST_SAMPLES)})
    w, h = meta["width"], meta["height"]
    ff = [find_bin("ffmpeg"), "-v", "error"]
    one = ["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]

    def measure(ms: int) -> tuple[int, float] | None:
        at = ms / 1000 + 0.02
        color = "0x%02X%02X%02X" % KEY
        # One flat frame stamped with the time wanted, so the captions before it needn't be drawn.
        still = f"color=c={color}:s={w}x{h}:r=25:d=0.04,format=rgb24,setpts=PTS+{at:.3f}/TB,{ass_filter(ass, ctx.get('fonts_dir'))}"
        drawn = next(raw_frames([*ff, "-f", "lavfi", "-i", still, "-fps_mode", "passthrough", *one], w, h), None)
        frame = next(raw_frames([*ff, "-ss", f"{at:.3f}", "-i", str(video), *one], w, h), None)
        ratio = letter_contrast(frame, drawn) if drawn is not None and frame is not None else None
        return (ms, ratio) if ratio else None

    with ThreadPoolExecutor(4) as pool:
        return [r for r in pool.map(measure, picks) if r]


def norm(word: str) -> str:
    return re.sub(r"[^\w]", "", word).lower()


def check_speech(video: Path, words: list[dict], suppress: list[dict], dur: float) -> list[dict]:
    """Compare the captions with what is really said in the finished sound."""
    import asr_worker

    def listen(start: float, length: float) -> list[dict]:
        with tempfile.TemporaryDirectory(prefix="zeiko_captions_") as tmp:
            wav = Path(tmp) / "speech.wav"
            subprocess.run(
                [find_bin("ffmpeg"), "-y", "-v", "error", "-ss", f"{start:.3f}", "-t", f"{length:.3f}", "-i", str(video), "-vn",
                 "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", str(wav)],
                check=True,
            )
            return asr_worker.run_parakeet(wav, "nemo-parakeet-tdt-0.6b-v3")

    limit = min(dur, SPEECH_SEC)
    heard = listen(0, limit)
    captions = [w for w in words if w["start_ms"] < limit * 1000 - 500 and norm(w["text"])]
    heard = [w for w in heard if norm(w["text"])]
    if len(captions) < 5 or len(heard) < 5:
        return []
    matcher = SequenceMatcher(None, [norm(w["text"]) for w in captions], [norm(w["text"]) for w in heard], autojunk=False)
    offsets, findings, second_looks = [], [], 0
    for tag, a0, a1, b0, b1 in matcher.get_opcodes():
        if tag == "equal":
            offsets += [(captions[a]["start_ms"], captions[a]["start_ms"] - heard[b]["start_ms"]) for a, b in zip(range(a0, a1), range(b0, b1))]
            continue
        said, shown = heard[b0:b1], captions[a0:a1]
        # The recogniser spells a name or number its own way; only a real gap matters.
        if len(shown) >= 4 and len(said) * 2 < len(shown):
            # Over music the recogniser sometimes skips a sentence, so listen to that part on its own.
            if second_looks < 4:
                second_looks += 1
                start = max(0, shown[0]["start_ms"] / 1000 - 0.5)
                again = {norm(w["text"]) for w in listen(start, shown[-1]["end_ms"] / 1000 + 0.5 - start)}
                if sum(norm(w["text"]) in again for w in shown) * 2 >= len(shown):
                    continue
            findings.append({
                "check": "speech", "severity": "warning",
                "ranges": [{"start_ms": shown[0]["start_ms"], "end_ms": shown[-1]["end_ms"], "peak_ms": shown[0]["start_ms"]}],
                "message": f"The captions say \"{' '.join(w['text'] for w in shown)[:120]}\" but that isn't heard.",
                "fix": "Check the transcript there, or cut those words.",
            })
        elif len(said) >= 4 and len(shown) * 2 < len(said):
            st, en = said[0]["start_ms"], said[-1]["end_ms"]
            if any(r["start_ms"] <= en and r["end_ms"] >= st for r in suppress):
                continue
            findings.append({
                "check": "speech", "severity": "warning",
                "ranges": [{"start_ms": st, "end_ms": en, "peak_ms": st}],
                "message": f"\"{' '.join(w['text'] for w in said)[:120]}\" is spoken without a caption.",
                "fix": "Run `transcribe` again, or un-cut those words. Fine if another voice is on purpose uncaptioned.",
            })
    if len(captions) >= 10 and len(offsets) < len(captions) * 0.4:
        return [{
            "check": "speech", "severity": "problem", "ranges": [],
            "message": f"Only {round(100 * len(offsets) / len(captions))}% of the caption words are heard in the video.",
            "fix": "The transcript probably belongs to another recording: run `transcribe` on the current A-roll.",
        }]
    # A drift shows in many neighbouring words at once, so judge ten seconds at a time.
    late: dict[int, list[int]] = {}
    for ms, off in offsets:
        late.setdefault(ms // 10000, []).append(off)
    hits = [(k * 10000, median(v)) for k, v in sorted(late.items()) if len(v) >= 5 and abs(median(v)) > LATE_MS]
    if hits:
        worst = max(hits, key=lambda x: abs(x[1]))
        findings.insert(0, {
            "check": "timing", "severity": "problem",
            "ranges": [{"start_ms": ms, "end_ms": ms + 10000, "peak_ms": ms} for ms, _ in hits],
            "message": f"Captions run up to {abs(worst[1]) / 1000:.1f}s {'behind' if worst[1] > 0 else 'ahead of'} the voice.",
            "fix": "Transcribe the current A-roll again (`transcribe`), then render.",
        })
    return findings


def judge(ctx: dict, seen: dict, contrast: list) -> list[dict]:
    zone, tall = ctx["safe_zone"], ctx["aspect_ratio"] == "9:16"
    step, boxes = seen["step"], seen["boxes"]
    broll = [b for b in ctx.get("broll", []) if b.get("layout") in ("fullscreen", "card-top", "split-top")]
    on_broll = lambda ms: any(b["start_ms"] <= ms <= b["end_ms"] for b in broll)  # noqa: E731
    findings = []

    speaker, cutaway = [], []
    for (ms, box), faces in zip(boxes, seen["faces"]):
        cover = max((overlap(box, f) for f in faces), default=0.0) if box else 0.0
        if cover >= FACE_COVER:
            (cutaway if on_broll(ms) else speaker).append((ms, cover))
    floor = 1 - zone["bottom"]
    captions = [b for _, b in boxes if b]
    height = sorted(b[3] - b[1] for b in captions)[int(len(captions) * 0.9)] if captions else 0.08
    for hits, severity in ((speaker, "problem"), (cutaway, "warning")):
        found = ranges_of(hits, step)
        if not found:
            continue
        spans = [(r["start_ms"], r["end_ms"]) for r in found]
        chins = [f[3] for (ms, _), fs in zip(boxes, seen["faces"]) for f in fs if any(a <= ms <= b for a, b in spans)]
        # Room for where the chin usually is; a moment's lean doesn't rule a height out.
        want = round(sorted(chins)[int(len(chins) * 0.9)] + 0.04 + height, 2) if chins else 1.0
        if severity == "warning":
            fix = "Mute captions there (`caption_suppress_ranges`), move the B-roll, or accept it if the face isn't the point."
        elif want <= floor:
            fix = f"Set `caption_y` to {want} (below the chin, above the app's buttons)."
        else:
            fix = "The face fills the space captions need: use a smaller zoom there, or mute them with `caption_suppress_ranges` and use a type card."
        what = "a face in the B-roll" if severity == "warning" else "the speaker's face"
        findings.append({"check": "face", "severity": severity, "ranges": found, "message": f"Captions cover {what}.", "fix": fix})

    app = "TikTok, Reels and Shorts" if tall else "the video player"
    low = ranges_of([(ms, b[3]) for ms, b in boxes if b and b[3] > floor + 0.015], step)
    if low:
        findings.append({
            "check": "safe-zone", "severity": "problem" if tall else "warning", "ranges": low,
            "message": f"Captions sit where {app} draw their own text and controls.",
            "fix": f"Set `caption_y` to {round(floor, 2)} or less.",
        })
    high = ranges_of([(ms, 1 - b[1]) for ms, b in boxes if b and b[1] < zone["top"] - 0.015], step)
    if high:
        findings.append({
            "check": "safe-zone", "severity": "problem" if tall else "warning", "ranges": high,
            "message": f"Captions sit under the top bar of {app}.",
            "fix": f"Set `caption_y` to {round(zone['top'] + height, 2)} or more.",
        })
    if tall:
        right = 1 - zone["right"]
        side = ranges_of(
            [(ms, b[2]) for ms, b in boxes if b and b[2] > right + 0.04 and b[3] > SIDE_BUTTONS[0] and b[1] < SIDE_BUTTONS[1]], step
        )
        if side:
            findings.append({
                "check": "safe-zone", "severity": "warning", "ranges": side,
                "message": "Wide captions reach the like and share buttons on the right.",
                "fix": "Fine for a moment. If it goes on, use a style with fewer words per line, such as `viral-bounce`.",
            })

    for limit, severity in ((CONTRAST_FAIL, "problem"), (CONTRAST_WARN, "warning")):
        weak = [(ms, c) for ms, c in contrast if c < limit]
        # One frame on a bright flash is nothing; a tenth of the samples is a pattern.
        if len(weak) >= max(2, len(contrast) * 0.1):
            findings.append({
                "check": "contrast", "severity": severity,
                "ranges": [{"start_ms": ms, "end_ms": ms + 500, "peak_ms": ms} for ms, _ in sorted(weak, key=lambda x: x[1])[:6]],
                "message": f"Captions are hard to read against the picture (contrast down to {min(c for _, c in weak):.1f}:1).",
                "fix": "Use a style with an outline or box (`hormozi-pop`, `box-pill`, `editorial-sub`), or move `caption_y` to a calmer part of the frame.",
            })
            break

    clash = ranges_of(seen["graphics"], step)
    if clash:
        findings.append({
            "check": "graphics", "severity": "warning", "ranges": clash,
            "message": "Captions run into on-screen graphics.",
            "fix": "Add those times to `caption_suppress_ranges`, or move the graphic.",
        })
    return findings


def write_sheet(video: Path, findings: list[dict], out: Path) -> bool:
    """The worst moment of each finding, in order, six at most."""
    times = [r["peak_ms"] for f in findings for r in f["ranges"][:2]][:6]
    if not times:
        return False
    out.parent.mkdir(parents=True, exist_ok=True)
    cmd = [find_bin("ffmpeg"), "-y", "-v", "error"]
    for ms in times:
        cmd += ["-ss", f"{ms / 1000 + 0.05:.3f}", "-i", str(video)]
    n = len(times)
    parts = [f"[{i}:v]trim=end_frame=1,scale=300:-2,setsar=1[f{i}]" for i in range(n)]
    parts.append("".join(f"[f{i}]" for i in range(n)) + f"concat=n={n}:v=1,tile={n}x1:padding=6[o]")
    cmd += ["-filter_complex", ";".join(parts), "-map", "[o]", "-frames:v", "1", str(out)]
    return subprocess.run(cmd, stderr=subprocess.DEVNULL).returncode == 0 and out.exists()


def main() -> None:
    ap = argparse.ArgumentParser(description="Check the captions of a finished render.")
    ap.add_argument("--context", required=True, help="JSON written by the engine: video, ass, words, safe zone, overlays")
    args = ap.parse_args()
    try:
        ctx = json.loads(Path(strip_win_prefix(args.context)).read_text(encoding="utf-8"))
        video, ass = Path(strip_win_prefix(ctx["video"])), Path(strip_win_prefix(ctx["ass"]))
        meta = probe_video(video)
        with ThreadPoolExecutor(1) as pool:
            speech = pool.submit(check_speech, video, ctx.get("words", []), ctx.get("suppress", []), meta["duration_sec"])
            seen = look(ctx, video, ass, meta)
            contrast = check_contrast(ctx, video, ass, meta, seen["boxes"])
            findings, skipped = judge(ctx, seen, contrast), []
            try:
                findings += speech.result()
            except Exception as exc:  # noqa: BLE001 - the picture checks still count
                skipped.append(f"speech ({exc})")
        if any(f["check"] in ("timing", "speech") and f["severity"] == "problem" for f in findings):
            # The captions belong to another version of the video, so where they sit means nothing.
            findings = [f for f in findings if f["check"] in ("timing", "speech")]
        findings.sort(key=lambda f: f["severity"] != "problem")
        sheet = Path(strip_win_prefix(ctx["sheet"]))
        has_sheet = write_sheet(video, findings, sheet)
        for f in findings:
            f["count"] = len(f["ranges"])
            f["ranges"] = f["ranges"][:6]
            for r in f["ranges"]:
                r.pop("_s", None)
                r["at"] = fmt_tc(r["start_ms"] / 1000)
        out = {
            "ok": True,
            "passed": not any(f["severity"] == "problem" for f in findings),
            "findings": findings,
            "sheet": str(sheet) if has_sheet else None,
        }
        if skipped:
            out["skipped"] = skipped
        print(json.dumps(out))
    except Exception as exc:  # noqa: BLE001 - the caller needs JSON, not a traceback
        print(json.dumps({"ok": False, "error": str(exc)}))
        sys.exit(1)


if __name__ == "__main__":
    main()
