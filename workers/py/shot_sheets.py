#!/usr/bin/env python3
"""
Cutroom Shot Segmentation & Contact Sheet Generator (shot_sheets.py).

Segments multi-minute vlog / gym / B-roll clips into numbered shots via ffmpeg
scene-change detection (with uniform interval fallback when few cuts exist),
extracts 3 representative frames per shot (start/mid/end), tiles them into
labeled contact sheets (`shots_01.jpg`, ...), and writes `shots.json`.

Uses Pillow (PIL) when installed for crisp typography, and falls back seamlessly
to ffmpeg `tile` so contact sheets always render with zero extra Python deps.

Prints a single valid JSON object to stdout; diagnostics go to stderr.
"""

from __future__ import annotations

import argparse
import json
import math
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


def strip_win_prefix(p: str) -> str:
    return p[4:] if p.startswith("\\\\?\\") else p


def find_bin(name: str) -> str:
    found = shutil.which(name)
    if found:
        return found
    home = Path.home()
    for c in (
        home / "scoop" / "shims" / f"{name}.exe",
        Path("C:/ProgramData/chocolatey/bin") / f"{name}.exe",
        Path("C:/ffmpeg/bin") / f"{name}.exe",
    ):
        if c.exists():
            return str(c)
    return name


def fmt_tc(sec: float) -> str:
    sec = max(0.0, sec)
    m = int(sec // 60)
    s = sec - m * 60
    return f"{m:02d}:{s:05.2f}"


def probe_video(path: Path) -> dict:
    ffprobe = find_bin("ffprobe")
    out = subprocess.check_output(
        [
            ffprobe,
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=codec_type,width,height,r_frame_rate:stream_side_data=rotation",
            "-of",
            "json",
            str(path),
        ],
        stderr=subprocess.DEVNULL,
    )
    data = json.loads(out.decode("utf-8", errors="ignore"))
    duration = float(data.get("format", {}).get("duration", 0.0) or 0.0)
    vstream = next((s for s in data.get("streams", []) if s.get("codec_type") == "video"), {})
    width = int(vstream.get("width", 0) or 0)
    height = int(vstream.get("height", 0) or 0)
    side = vstream.get("side_data_list") or [{}]
    rotated = any(int(s.get("rotation", 0) or 0) % 180 != 0 for s in side)
    fps_str = str(vstream.get("r_frame_rate", "30/1"))
    try:
        num, den = fps_str.split("/")
        fps = round(float(num) / max(1.0, float(den)), 3)
    except Exception:
        fps = 30.0
    return {"duration_sec": duration, "width": width, "height": height, "fps": fps, "rotated": rotated}


def detect_scene_cuts(input_path: Path, threshold: float) -> list[float]:
    ffmpeg = find_bin("ffmpeg")
    cmd = [
        ffmpeg,
        "-v",
        "info",
        "-i",
        str(input_path),
        "-vf",
        f"select='gt(scene,{threshold})',showinfo",
        "-an",
        "-f",
        "null",
        "-",
    ]
    proc = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    stderr_text = proc.stderr.decode("utf-8", errors="ignore")
    cuts = []
    for match in re.finditer(r"pts_time:([0-9]+(?:\.[0-9]+)?)", stderr_text):
        t = float(match.group(1))
        if t > 0.4 and (not cuts or (t - cuts[-1]) >= 0.6):
            cuts.append(t)
    return cuts


def build_shots(duration_sec: float, cuts: list[float], max_shots: int) -> list[dict]:
    if duration_sec <= 0.1:
        return []

    boundaries = [0.0] + [c for c in cuts if 0.3 < c < duration_sec - 0.3] + [duration_sec]
    raw_shots: list[tuple[float, float]] = []
    for a, b in zip(boundaries[:-1], boundaries[1:]):
        if b - a >= 0.25:
            raw_shots.append((a, b))

    # Fallback to uniform segmentation when very few scene cuts exist
    if len(raw_shots) <= 2 and duration_sec >= 6.0:
        target_n = min(max_shots, max(3, int(round(duration_sec / 4.0))))
        step = duration_sec / target_n
        raw_shots = [(i * step, (i + 1) * step) for i in range(target_n)]

    # Downsample evenly if too many shots
    if len(raw_shots) > max_shots:
        idxs = [int(round(i * (len(raw_shots) - 1) / (max_shots - 1))) for i in range(max_shots)]
        raw_shots = [raw_shots[i] for i in idxs]

    shots = []
    for idx, (s, e) in enumerate(raw_shots, start=1):
        dur = max(0.05, e - s)
        t1 = s + dur * 0.12
        t2 = s + dur * 0.50
        t3 = max(t2, e - dur * 0.12)
        shots.append(
            {
                "shot": idx,
                "start_sec": round(s, 3),
                "end_sec": round(e, 3),
                "duration_sec": round(dur, 3),
                "start_tc": fmt_tc(s),
                "end_tc": fmt_tc(e),
                "sample_times": [round(t1, 3), round(t2, 3), round(t3, 3)],
            }
        )
    return shots


def extract_frame(input_path: Path, timestamp: float, out_jpg: Path, thumb_w: int = 320) -> bool:
    ffmpeg = find_bin("ffmpeg")
    cmd = [
        ffmpeg,
        "-y",
        "-v",
        "error",
        "-ss",
        f"{max(0.0, timestamp):.3f}",
        "-i",
        str(input_path),
        "-frames:v",
        "1",
        "-vf",
        f"scale={thumb_w}:-2:flags=lanczos",
        "-q:v",
        "3",
        str(out_jpg),
    ]
    proc = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return proc.returncode == 0 and out_jpg.exists() and out_jpg.stat().st_size > 100


def render_sheet_pillow(
    shots_chunk: list[dict], frame_map: dict[int, list[Path]], out_path: Path, sheet_idx: int, total_sheets: int
) -> bool:
    try:
        from PIL import Image, ImageDraw  # type: ignore
    except Exception:
        return False

    # Inspect first valid thumbnail to lock dimensions
    sample_w, sample_h = 320, 180
    for s in shots_chunk:
        for p in frame_map.get(s["shot"], []):
            if p.exists():
                with Image.open(p) as im:
                    sample_w, sample_h = im.size
                break

    pad = 16
    row_header_h = 26
    top_banner_h = 44
    cols = 3
    rows = len(shots_chunk)
    sheet_w = pad + cols * (sample_w + pad)
    sheet_h = top_banner_h + rows * (row_header_h + sample_h + pad) + pad

    canvas = Image.new("RGB", (sheet_w, sheet_h), (12, 15, 22))
    draw = ImageDraw.Draw(canvas)
    draw.text(
        (pad, 14),
        f"CUTROOM SHOT SHEET {sheet_idx}/{total_sheets}  ·  Shots #{shots_chunk[0]['shot']:02d}-#{shots_chunk[-1]['shot']:02d}",
        fill=(232, 238, 250),
    )

    for r, shot in enumerate(shots_chunk):
        y_hdr = top_banner_h + r * (row_header_h + sample_h + pad)
        label = (
            f"SHOT {shot['shot']:02d}   [{shot['start_tc']} -> {shot['end_tc']}]   "
            f"({shot['duration_sec']:.2f}s)"
        )
        draw.rectangle([pad, y_hdr, sheet_w - pad, y_hdr + row_header_h - 4], fill=(22, 28, 42))
        draw.text((pad + 8, y_hdr + 5), label, fill=(147, 197, 253))

        y_img = y_hdr + row_header_h
        frames = frame_map.get(shot["shot"], [])
        for c in range(cols):
            x_img = pad + c * (sample_w + pad)
            if c < len(frames) and frames[c].exists():
                with Image.open(frames[c]) as im:
                    resized = im.resize((sample_w, sample_h))
                    canvas.paste(resized, (x_img, y_img))
            else:
                draw.rectangle([x_img, y_img, x_img + sample_w, y_img + sample_h], fill=(28, 34, 48))

    out_path.parent.mkdir(parents=True, exist_ok=True)
    canvas.save(str(out_path), format="JPEG", quality=90)
    return True


def render_sheet_ffmpeg(
    shots_chunk: list[dict], frame_map: dict[int, list[Path]], out_path: Path, tmp_dir: Path
) -> bool:
    """Zero-dependency ffmpeg tile fallback when Pillow is not installed."""
    ffmpeg = find_bin("ffmpeg")
    ordered: list[Path] = []
    for shot in shots_chunk:
        frames = frame_map.get(shot["shot"], [])
        for idx in range(3):
            if idx < len(frames) and frames[idx].exists():
                ordered.append(frames[idx])
            elif ordered:
                ordered.append(ordered[-1])

    if not ordered:
        return False

    # Copy/stage sequential images for ffmpeg image2 input
    stage_dir = tmp_dir / f"stage_{out_path.stem}"
    stage_dir.mkdir(parents=True, exist_ok=True)
    for idx, src in enumerate(ordered, start=1):
        shutil.copy2(src, stage_dir / f"f_{idx:03d}.jpg")

    rows = len(shots_chunk)
    cmd = [
        ffmpeg,
        "-y",
        "-v",
        "error",
        "-i",
        str(stage_dir / "f_%03d.jpg"),
        "-vf",
        f"tile=3x{rows}:padding=12:margin=16:color=0x0c0f16",
        "-frames:v",
        "1",
        "-q:v",
        "3",
        str(out_path),
    ]
    proc = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    return proc.returncode == 0 and out_path.exists()


def main() -> None:
    parser = argparse.ArgumentParser(description="Cutroom shot segmentation & contact sheet generator.")
    parser.add_argument("--input", required=True, help="Path to source video.")
    parser.add_argument("--out-dir", required=True, help="Output directory for shots.json and contact sheets.")
    parser.add_argument("--max-shots", type=int, default=36, help="Maximum shots to extract (default: 36).")
    parser.add_argument("--threshold", type=float, default=0.28, help="FFmpeg scene-change threshold (default: 0.28).")
    args = parser.parse_args()

    try:
        in_path = Path(strip_win_prefix(args.input)).resolve()
        if not in_path.exists():
            raise FileNotFoundError(f"Input video not found: {in_path}")

        out_dir = Path(strip_win_prefix(args.out_dir)).resolve()
        out_dir.mkdir(parents=True, exist_ok=True)

        meta = probe_video(in_path)
        cuts = detect_scene_cuts(in_path, float(args.threshold))
        shots = build_shots(meta["duration_sec"], cuts, max(1, int(args.max_shots)))

        sheets: list[str] = []
        with tempfile.TemporaryDirectory(prefix="cutroom_shots_") as tmp:
            tmp_dir = Path(tmp)
            frame_map: dict[int, list[Path]] = {}
            for shot in shots:
                frames: list[Path] = []
                for k, ts in enumerate(shot["sample_times"], start=1):
                    out_f = tmp_dir / f"s{shot['shot']:03d}_{k}.jpg"
                    if extract_frame(in_path, ts, out_f):
                        frames.append(out_f)
                frame_map[shot["shot"]] = frames

            per_sheet = 6
            total_sheets = max(1, math.ceil(len(shots) / per_sheet)) if shots else 0
            for idx in range(total_sheets):
                chunk = shots[idx * per_sheet : (idx + 1) * per_sheet]
                sheet_path = out_dir / f"shots_{idx + 1:02d}.jpg"
                rendered = render_sheet_pillow(chunk, frame_map, sheet_path, idx + 1, total_sheets)
                if not rendered:
                    rendered = render_sheet_ffmpeg(chunk, frame_map, sheet_path, tmp_dir)
                if rendered:
                    sheets.append(str(sheet_path))

        shots_json = out_dir / "shots.json"
        doc = {
            "source": str(in_path),
            **meta,
            "threshold": float(args.threshold),
            "shot_count": len(shots),
            "shots": shots,
            "sheets": sheets,
        }
        shots_json.write_text(json.dumps(doc, indent=2), encoding="utf-8")

        sys.stdout.write(
            json.dumps(
                {
                    "ok": True,
                    "shot_count": len(shots),
                    "shots_json": str(shots_json),
                    "sheets": sheets,
                }
            )
            + "\n"
        )
    except Exception as exc:
        sys.stdout.write(
            json.dumps(
                {
                    "ok": False,
                    "shot_count": 0,
                    "shots_json": None,
                    "sheets": [],
                    "error": str(exc),
                }
            )
            + "\n"
        )
        sys.exit(1)


if __name__ == "__main__":
    main()
