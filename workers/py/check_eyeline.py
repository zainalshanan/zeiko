#!/usr/bin/env python3
"""
Zeiko eyeline check (check_eyeline.py).

Finds the moments in a talking-head clip where the speaker turns or drops their head away from
where they normally look: reading a script, checking notes, reaching for the camera. A transcript
can't show these. It only reports: a turn can be deliberate (looking away to cut into the next clip),
so the director decides what each one is. Runs locally on the CPU (YuNet face landmarks through ONNX Runtime), about 20x
faster than real time.

It measures head direction against the speaker's own usual pose, so an interview framed off-axis is
fine. It cannot see an eyes-only glance with a still head; the sheet is there for a human-style look.

Prints one JSON object to stdout; diagnostics go to stderr.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path

from shot_sheets import find_bin, fmt_tc, probe_video, strip_win_prefix

MODEL = Path(__file__).resolve().parent / "models" / "face_yunet_2023mar.onnx"
SIZE = 640  # the model's fixed input
FPS = 10
WINDOW_SEC = 30.0  # the "usual pose" is worked out over this long, so joined takes may differ
FRONTAL_YAW = 0.05  # facing the lens: the nose sits over the middle of the face
FRONTAL_SHARE = 0.15  # seen facing the lens this often, that is the pose to compare with
YAW_LIMIT = 0.075  # sideways turn, as a fraction of face height
DOWN_LIMIT = 0.085  # head dropped: the nose slides towards the mouth
DROP_LIMIT = 0.10  # head dropped: the eyes sink in the frame (fraction of face height)...
DROP_PITCH = 0.045  # ...while the head also tips down, so leaning or a reframed take does not count
POSITION_SEC = 6.0  # position drifts and jumps between takes, so compare it over a shorter time
MIN_MS = 200
MERGE_MS = 400
EDGE_MS = 700  # this close to the start or end of the clip, it may be a planned transition
MAX_SHEET = 24


def open_model():
    import onnxruntime as ort

    opts = ort.SessionOptions()
    opts.log_severity_level = 3
    return ort.InferenceSession(str(MODEL), opts, providers=["CPUExecutionProvider"])


def detect_faces(session, frame, min_score: float = 0.5) -> list:
    """(score, [left, top, right, bottom], 5 landmarks) for every hit in a SIZE x SIZE BGR frame.
    Neighbouring hits on the same face are not merged."""
    import numpy as np

    names = [o.name for o in session.get_outputs()]
    out = dict(zip(names, session.run(None, {session.get_inputs()[0].name: frame})))
    faces = []
    for stride in (8, 16, 32):
        cols = SIZE // stride
        score = np.sqrt(
            np.clip(out[f"cls_{stride}"].reshape(-1), 0, 1) * np.clip(out[f"obj_{stride}"].reshape(-1), 0, 1)
        )
        for i in np.nonzero(score > min_score)[0]:
            cell = np.array([i % cols, i // cols])
            dx, dy, dw, dh = out[f"bbox_{stride}"].reshape(-1, 4)[i]
            cx, cy = (cell + (dx, dy)) * stride
            w, h = np.exp((dw, dh)) * stride
            points = (out[f"kps_{stride}"].reshape(-1, 5, 2)[i] + cell) * stride
            faces.append((float(score[i]), [cx - w / 2, cy - h / 2, cx + w / 2, cy + h / 2], points))
    return faces


def face_pose(session, frame):
    """(yaw, pitch, eye height, face height, chin height) of the largest face in a SIZE x SIZE BGR frame, or None."""
    faces = detect_faces(session, frame)
    if not faces:
        return None

    def rank(face):
        # Largest face first; among near-identical boxes on it, the most confident.
        score, (left, top, right, bottom), _ = face
        return round((right - left) * (bottom - top) / 4000.0) + score

    _, (_, top, _, chin), (eye_a, eye_b, nose, mouth_a, mouth_b) = max(faces, key=rank)
    face_h = chin - top
    eyes, mouth = (eye_a + eye_b) / 2, (mouth_a + mouth_b) / 2
    yaw = (nose[0] - (eyes[0] + mouth[0]) / 2) / max(1.0, face_h)
    pitch = (nose[1] - eyes[1]) / max(1.0, mouth[1] - eyes[1])
    return float(yaw), float(pitch), float(eyes[1]), float(face_h), float(chin)


def track(path: Path, meta: dict) -> list:
    """Head pose at FPS for the whole clip; None where no face is visible."""
    import numpy as np

    session = open_model()
    vf = f"fps={FPS},scale={SIZE}:{SIZE}:force_original_aspect_ratio=decrease,pad={SIZE}:{SIZE}:0:(oh-ih)/2"
    proc = subprocess.Popen(
        [find_bin("ffmpeg"), "-v", "error", "-i", str(path), "-an", "-vf", vf, "-f", "rawvideo", "-pix_fmt", "bgr24", "-"],
        stdout=subprocess.PIPE,
    )
    poses = []
    n = SIZE * SIZE * 3
    while True:
        buf = proc.stdout.read(n)
        if len(buf) < n:
            break
        frame = np.frombuffer(buf, np.uint8).reshape(SIZE, SIZE, 3).transpose(2, 0, 1)[None].astype(np.float32)
        poses.append(face_pose(session, frame))
    if proc.wait() != 0 or not poses:
        raise RuntimeError(f"Could not read video frames from {path.name}")
    return poses


def usual_pose(near: list) -> tuple[float, float]:
    """(yaw, pitch) of the speaker talking to camera. The plain median is wrong for a take where they
    read the script half the time, so facing the lens wins whenever they do it often enough. Someone
    filmed off-axis (an interview) never does, and is compared with their own median."""
    from statistics import median

    frontal = [q for q in near if abs(q[0]) < FRONTAL_YAW]
    pick = frontal if len(frontal) >= FRONTAL_SHARE * len(near) else near
    return median(q[0] for q in pick), median(q[1] for q in pick)


def find_ranges(poses: list) -> list[dict]:
    """Stretches where the head is turned or dropped compared with the poses around them."""
    from statistics import median

    half = int(WINDOW_SEC * FPS / 2)
    close = int(POSITION_SEC * FPS / 2)
    marks: list[tuple[int, str, float]] = []
    for i, p in enumerate(poses):
        if p is None:
            continue
        near = [q for q in poses[max(0, i - half) : i + half + 1] if q]
        # Median of 3 frames, so one bad detection doesn't count.
        here = [q for q in poses[max(0, i - 1) : i + 2] if q]
        base_yaw, base_pitch = usual_pose(near)
        yaw = median(q[0] for q in here) - base_yaw
        down = median(q[1] for q in here) - base_pitch
        beside = [q for q in poses[max(0, i - close) : i + close + 1] if q]
        drop = (median(q[2] for q in here) - median(q[2] for q in beside)) / median(q[3] for q in beside)
        dropped = down / DOWN_LIMIT
        if down >= DROP_PITCH:
            dropped = max(dropped, drop / DROP_LIMIT)
        strength = max(abs(yaw) / YAW_LIMIT, dropped)
        if strength >= 1.0:
            side = "left" if yaw < 0 else "right"
            marks.append((i, "down" if dropped > abs(yaw) / YAW_LIMIT else side, strength))

    ranges: list[dict] = []
    for i, direction, strength in marks:
        ms = int(i * 1000 / FPS)
        if ranges and ms - ranges[-1]["end_ms"] <= MERGE_MS:
            r = ranges[-1]
            r["end_ms"] = ms + 1000 // FPS
            if strength > r["_peak"]:
                r.update(direction=direction, _peak=strength, peak_ms=ms)
        else:
            ranges.append(
                {"start_ms": ms, "end_ms": ms + 1000 // FPS, "peak_ms": ms, "direction": direction, "_peak": strength}
            )
    kept = [r for r in ranges if r["end_ms"] - r["start_ms"] >= MIN_MS]
    for r in kept:
        r["strength"] = round(r.pop("_peak"), 2)
    return kept


def add_words(ranges: list[dict], words_json: Path, source: Path) -> None:
    """Say what is spoken over each range, when the transcript belongs to this file."""
    try:
        doc = json.loads(words_json.read_text(encoding="utf-8"))
        if Path(strip_win_prefix(doc.get("source_media", ""))).name != source.name:
            return
        for r in ranges:
            said = [w["text"] for w in doc["words"] if w["start_ms"] < r["end_ms"] and w["end_ms"] > r["start_ms"] and not w.get("cut")]
            r["words"] = " ".join(said)
    except (OSError, ValueError, KeyError):
        pass


def write_sheet(path: Path, ranges: list[dict], out: Path) -> bool:
    """One frame per range at its strongest moment, in order, six per row."""
    picks = ranges[:MAX_SHEET]
    cmd = [find_bin("ffmpeg"), "-y", "-v", "error"]
    for r in picks:
        cmd += ["-ss", f"{r['peak_ms'] / 1000:.3f}", "-i", str(path)]
    cols = min(6, len(picks))
    rows = -(-len(picks) // cols)
    parts = [f"[{i}:v]trim=end_frame=1,scale=240:-2,setsar=1[f{i}]" for i in range(len(picks))]
    joined = "".join(f"[f{i}]" for i in range(len(picks)))
    parts.append(f"{joined}concat=n={len(picks)}:v=1,tile={cols}x{rows}:padding=6[o]")
    cmd += ["-filter_complex", ";".join(parts), "-map", "[o]", "-frames:v", "1", str(out)]
    return subprocess.run(cmd, stderr=subprocess.DEVNULL).returncode == 0 and out.exists()


def main() -> None:
    ap = argparse.ArgumentParser(description="Find where a speaker looks away from camera.")
    ap.add_argument("--input", required=True)
    ap.add_argument("--out-dir", required=True)
    ap.add_argument("--words", help="words.json, to report what is said during each range")
    args = ap.parse_args()
    try:
        src = Path(strip_win_prefix(args.input)).resolve()
        if not src.exists():
            raise FileNotFoundError(f"Input video not found: {src}")
        meta = probe_video(src)
        poses = track(src, meta)
        seen = sum(1 for p in poses if p)
        result: dict = {"ok": True, "input": src.name, "duration_ms": int(meta["duration_sec"] * 1000)}
        result["face_visible_pct"] = round(100 * seen / len(poses))
        ranges = find_ranges(poses) if seen >= FPS else []
        if args.words:
            add_words(ranges, Path(strip_win_prefix(args.words)), src)
        for r in ranges:
            r["at"] = fmt_tc(r["start_ms"] / 1000)
            if r["start_ms"] <= EDGE_MS:
                r["edge"] = "start"
            elif r["end_ms"] >= result["duration_ms"] - EDGE_MS:
                r["edge"] = "end"
        if seen:
            # How low the chin gets, as a fraction of the frame (assumes the clip fills it).
            chins = sorted(p[4] for p in poses if p)
            w, h = meta["width"], meta["height"]
            if meta.get("rotated"):
                w, h = h, w
            tall = SIZE * min(1.0, h / w) if w else SIZE
            result["chin_y"] = round((chins[int(len(chins) * 0.95)] - (SIZE - tall) / 2) / tall, 3)
        result["looks_away"] = ranges
        result["sheet"] = None
        if ranges:
            out_dir = Path(strip_win_prefix(args.out_dir))
            out_dir.mkdir(parents=True, exist_ok=True)
            sheet = out_dir / f"eyeline_{src.stem}.png"
            if write_sheet(src, ranges, sheet):
                result["sheet"] = str(sheet)
        print(json.dumps(result))
    except Exception as exc:  # noqa: BLE001 - the caller needs JSON, not a traceback
        print(json.dumps({"ok": False, "error": str(exc)}))
        sys.exit(1)


if __name__ == "__main__":
    main()
