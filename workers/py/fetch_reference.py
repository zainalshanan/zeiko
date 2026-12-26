#!/usr/bin/env python3
"""
Zeiko reference fetcher (fetch_reference.py).

Downloads a video from a link (TikTok, Reels, Shorts, YouTube, X...) with yt-dlp so its style can be
studied, then measures it: pacing, cut times, sound, the opening seconds frame by frame and what is
said. The file lands in raw/ and the caller tags it `reference`: something to learn from, never
footage to cut in.

Only what the link shows to anyone is fetched: no logins, no browser cookies.
Prints one JSON object to stdout; diagnostics go to stderr.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path
from urllib.parse import urlparse

from shot_sheets import detect_scene_cuts, find_bin, probe_video, strip_win_prefix

HERE = Path(__file__).resolve().parent
UPDATE_EVERY_SEC = 12 * 3600
SIGN_IN = re.compile(r"log ?in|sign in|cookies|private|not a bot|confirm your age|members-only|requires authentication", re.I)


def yt_dlp(args: list[str]) -> subprocess.CompletedProcess:
    cmd = [sys.executable, "-m", "yt_dlp", "--ignore-config", "--no-playlist", "--no-warnings", "--js-runtimes", "node", *args]
    return subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace")


def update_yt_dlp() -> bool:
    """Sites change and break old versions, so get the newest one, at most twice a day."""
    stamp = Path(sys.prefix) / ".yt-dlp-updated"
    if stamp.exists() and time.time() - stamp.stat().st_mtime < UPDATE_EVERY_SEC:
        return False
    uv = shutil.which("uv") or shutil.which("uv", path=str(HERE.parents[1] / ".runtime" / "uv"))
    if not uv:
        return False
    print("Updating yt-dlp", file=sys.stderr, flush=True)
    done = subprocess.run(
        [uv, "pip", "install", "--python", sys.executable, "-U", "yt-dlp[default]"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
    )
    stamp.touch()
    return done.returncode == 0


def slug(text: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")[:48]


def download(url: str, out_dir: Path, name: str | None, max_sec: int) -> tuple[Path, dict]:
    probe = yt_dlp(["-J", "--", url])
    if probe.returncode != 0 and not SIGN_IN.search(probe.stderr) and update_yt_dlp():
        probe = yt_dlp(["-J", "--", url])
    if probe.returncode != 0:
        raise RuntimeError(explain(probe.stderr))
    info = json.loads(probe.stdout)
    if info.get("_type") == "playlist":
        entries = [e for e in info.get("entries") or [] if e]
        if not entries:
            raise RuntimeError("There is no video at that link (it may be a photo post). Attach the file or screenshots instead.")
        info = entries[0]
    if info.get("is_live"):
        raise RuntimeError("That is a live stream. Use a link to a finished video.")

    stem = slug(name or "") or "ref-" + (slug(info.get("title") or "") or slug(str(info.get("id"))) or "video")
    target = out_dir / f"{stem}.mp4"
    n = 2
    while target.exists():
        target = out_dir / f"{stem}-{n}.mp4"
        n += 1
    args = [
        "-f", "bv*[vcodec^=avc1]+ba[ext=m4a]/b[ext=mp4]/bv*+ba/b", "-S", "res:1080",
        "--merge-output-format", "mp4", "--remux-video", "mp4", "--max-filesize", "1500M",
        "-o", str(target.with_suffix("")).replace("%", "%%") + ".%(ext)s",
    ]
    if (info.get("duration") or 0) > max_sec:
        args += ["--download-sections", f"*0-{max_sec}"]
    got = yt_dlp([*args, "--", url])
    if got.returncode != 0 or not target.is_file():
        for part in out_dir.glob(f"{target.stem}*.part*"):
            part.unlink(missing_ok=True)
        raise RuntimeError(explain(got.stderr))
    return target, info


def explain(stderr: str) -> str:
    last = next((ln for ln in reversed(stderr.splitlines()) if ln.startswith("ERROR")), "").replace("ERROR: ", "")
    if SIGN_IN.search(last):
        return (
            "This site only shows that video to people who are signed in, so Zeiko can't fetch it. "
            "Save it yourself and attach the file: it works the same."
        )
    return f"Couldn't download that link: {last[:300] or 'no reason given'}. Attaching the file works too."


def opening_sheet(video: Path, out: Path, dur: float) -> bool:
    """Eight frames from the first three seconds: the hook decides everything."""
    span = min(3.0, max(0.5, dur))
    cmd = [find_bin("ffmpeg"), "-y", "-v", "error", "-t", f"{span:.2f}", "-i", str(video), "-vf",
           f"fps={8 / span:.4f},scale=270:-2,tile=8x1:padding=6", "-frames:v", "1", str(out)]
    return subprocess.run(cmd, stderr=subprocess.DEVNULL).returncode == 0 and out.exists()


def spoken(video: Path, out_dir: Path) -> dict:
    import asr_worker

    wav = out_dir / "speech.wav"
    try:
        subprocess.run(
            [find_bin("ffmpeg"), "-y", "-v", "error", "-i", str(video), "-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", str(wav)],
            check=True,
        )
        words = asr_worker.run_parakeet(wav, "nemo-parakeet-tdt-0.6b-v3")
    finally:
        wav.unlink(missing_ok=True)
    if not words:
        return {}
    lines, line = [], []
    for w in words:
        line.append(w)
        if w["text"].endswith((".", "?", "!")) or len(line) >= 16:
            lines.append(line)
            line = []
    if line:
        lines.append(line)
    text = "\n".join(f"{ln[0]['start_ms'] / 1000:6.1f}s  {' '.join(w['text'] for w in ln)}" for ln in lines)
    path = out_dir / "transcript.txt"
    path.write_text(text + "\n", encoding="utf-8")
    talk = (words[-1]["end_ms"] - words[0]["start_ms"]) / 60000
    return {
        "transcript": str(path),
        "opening_line": " ".join(w["text"] for w in words if w["start_ms"] < 4000),
        "words_per_minute": round(len(words) / talk) if talk > 0.05 else None,
    }


def main() -> None:
    ap = argparse.ArgumentParser(description="Fetch and measure a reference video from a link.")
    ap.add_argument("--url", required=True)
    ap.add_argument("--raw-dir", required=True)
    ap.add_argument("--qa-dir", required=True)
    ap.add_argument("--name")
    ap.add_argument("--max-sec", type=int, default=300)
    args = ap.parse_args()
    try:
        link = urlparse(args.url.strip())
        if link.scheme not in ("http", "https") or not link.netloc:
            raise ValueError("Give a full link starting with https://")
        raw = Path(strip_win_prefix(args.raw_dir))
        raw.mkdir(parents=True, exist_ok=True)
        video, info = download(args.url.strip(), raw, args.name, max(5, args.max_sec))

        out_dir = Path(strip_win_prefix(args.qa_dir)) / video.stem
        out_dir.mkdir(parents=True, exist_ok=True)
        study = subprocess.run(
            [sys.executable, str(HERE / "analyze_reference.py"), "--input", str(video), "--out-dir", str(out_dir)],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, encoding="utf-8", env={**os.environ, "PYTHONUTF8": "1"},
        )
        measured = json.loads(study.stdout) if study.returncode == 0 else {}
        # Whether a stranger's video passes Zeiko's export checks is beside the point.
        (measured.get("summary") or {}).pop("qa_status", None)
        meta = probe_video(video)
        result = {
            "ok": True,
            "file": f"raw/{video.name}",
            "source": {
                "url": args.url.strip(),
                "title": (info.get("title") or "")[:140],
                "creator": info.get("uploader") or info.get("channel"),
                "duration_sec": info.get("duration"),
            },
            "summary": measured.get("summary"),
            "cut_times_sec": [round(t, 2) for t in detect_scene_cuts(video, 0.3)][:60],
            "contact_sheet": measured.get("contact_sheet"),
            "reference_md": measured.get("reference_md"),
        }
        opening = out_dir / "opening.png"
        if opening_sheet(video, opening, meta["duration_sec"]):
            result["opening_sheet"] = str(opening)
        try:
            result.update(spoken(video, out_dir))
        except Exception as exc:  # noqa: BLE001 - a silent video is still a reference
            print(f"[fetch_reference] no transcript: {exc}", file=sys.stderr)
        print(json.dumps(result))
    except Exception as exc:  # noqa: BLE001 - the caller needs JSON, not a traceback
        print(json.dumps({"ok": False, "error": str(exc)}))
        sys.exit(1)


if __name__ == "__main__":
    main()
