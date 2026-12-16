#!/usr/bin/env python3
"""
Cutroom Reference-Video Breakdown Worker (analyze_reference.py).

Inspired by rea-video's measurement-first VIDEO.md workflow: measures a reference video's
technical & pacing grammar (resolution/fps, cut density, avg seconds/beat, static holds,
luma/saturation, audio mean/peak/LUFS) and extracts a 6-frame visual strip (`ref_contact.png`)
plus a compact `REFERENCE.md` (~300 tokens) so the AI Director can study & emulate any style
without wasting context tokens.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

from qa_guardrails import (
    analyze_black_and_signal,
    analyze_ebur128,
    evaluate_checks,
    find_bin,
    probe_media,
    strip_win_prefix,
)


def measure_volumedetect(input_path: Path) -> dict:
    ffmpeg = find_bin("ffmpeg")
    proc = subprocess.run(
        [ffmpeg, "-nostats", "-i", str(input_path), "-vn", "-af", "volumedetect", "-f", "null", "-"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    )
    txt = proc.stderr.decode("utf-8", errors="ignore")
    mean_m = re.search(r"mean_volume:\s*(-?[0-9.]+)\s*dB", txt)
    max_m = re.search(r"max_volume:\s*(-?[0-9.]+)\s*dB", txt)
    return {
        "mean_db": float(mean_m.group(1)) if mean_m else None,
        "max_db": float(max_m.group(1)) if max_m else None,
    }


def make_contact_sheet(input_path: Path, out_png: Path, dur_sec: float) -> bool:
    ffmpeg = find_bin("ffmpeg")
    sample_fps = max(0.05, 6.0 / max(1.0, dur_sec))
    proc = subprocess.run(
        [
            ffmpeg,
            "-y",
            "-i",
            str(input_path),
            "-vf",
            f"fps={sample_fps:.4f},scale=360:-1,tile=3x2:padding=6:margin=6:color=0x111116",
            "-frames:v",
            "1",
            str(out_png),
        ],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    return proc.returncode == 0 and out_png.exists()


def main() -> None:
    parser = argparse.ArgumentParser(description="Analyze a reference video's pacing, framing & audio grammar.")
    parser.add_argument("--input", required=True)
    parser.add_argument("--out-dir", required=True)
    args = parser.parse_args()

    try:
        in_path = Path(strip_win_prefix(args.input)).resolve()
        if not in_path.exists():
            raise FileNotFoundError(f"Reference video not found: {in_path}")

        out_dir = Path(strip_win_prefix(args.out_dir)).resolve()
        out_dir.mkdir(parents=True, exist_ok=True)

        meta = probe_media(in_path)
        dur = max(0.1, float(meta.get("duration_sec", 0.0)))
        vis = analyze_black_and_signal(in_path) if meta.get("video") else {}
        loud = analyze_ebur128(in_path) if meta.get("audio") else {}
        vol = measure_volumedetect(in_path) if meta.get("audio") else {}
        overall, checks = evaluate_checks(meta, loud, vis, -14.0)

        contact_png = out_dir / "ref_contact.png"
        has_contact = make_contact_sheet(in_path, contact_png, dur) if meta.get("video") else False

        v = meta.get("video") or {}
        cuts = int(vis.get("scene_cuts", 0))
        avg_beat = round(dur / max(1, cuts + 1), 2)
        freeze_pct = round((float(vis.get("total_freeze_sec", 0.0)) / dur) * 100.0, 1)

        aspect = "unknown"
        if v.get("width") and v.get("height"):
            r = v["width"] / v["height"]
            aspect = "9:16" if r < 0.75 else ("16:9" if r > 1.4 else "1:1 / 4:5")

        ref_md = out_dir / "REFERENCE.md"
        md_lines = [
            f"# Reference Breakdown — `{in_path.name}`",
            "",
            f"- **Format:** `{v.get('width', 0)}x{v.get('height', 0)}` ({aspect}) @ `{v.get('fps', 0)}fps` · `{dur:.1f}s`",
            f"- **Pacing Rhythm:** `{cuts}` scene changes · **avg `{avg_beat}s` per visual beat**",
            f"- **Motion Density:** `{freeze_pct}%` static holds (max `{vis.get('max_freeze_sec', 0.0):.1f}s`)",
            f"- **Visual Tone:** avg luma `YAVG={vis.get('avg_luma')}` (range `{vis.get('min_luma')}–{vis.get('max_luma')}`), saturation `SATAVG={vis.get('avg_saturation')}`",
            f"- **Audio Profile:** `{loud.get('integrated_lufs')} LUFS` · peak `{loud.get('true_peak_dbtp')} dBTP` · mean `{vol.get('mean_db')} dB` · dynamic range `LRA={loud.get('lra_lu')} LU`",
            f"- **Contact Sheet:** `{contact_png.name}`" if has_contact else "- **Contact Sheet:** none",
            "",
            "## Directing Takeaways",
            f"- Target a visual beat / framing shift roughly every **{max(1.5, min(8.0, avg_beat)):.1f}s** to match this reference's energy.",
            "- Inspect `ref_contact.png` visually to capture exact palette hexes, shot-size variety, typography placement, and transitions before building original scenes.",
            "",
        ]
        ref_md.write_text("\n".join(md_lines), encoding="utf-8")

        sys.stdout.write(
            json.dumps(
                {
                    "ok": True,
                    "reference_md": str(ref_md),
                    "contact_sheet": str(contact_png) if has_contact else None,
                    "summary": {
                        "duration_sec": round(dur, 2),
                        "aspect": aspect,
                        "fps": v.get("fps"),
                        "scene_cuts": cuts,
                        "avg_sec_per_beat": avg_beat,
                        "static_hold_pct": freeze_pct,
                        "avg_luma": vis.get("avg_luma"),
                        "avg_saturation": vis.get("avg_saturation"),
                        "integrated_lufs": loud.get("integrated_lufs"),
                        "mean_db": vol.get("mean_db"),
                        "lra_lu": loud.get("lra_lu"),
                        "qa_status": overall,
                    },
                    "checks": checks,
                }
            )
            + "\n"
        )
    except Exception as exc:
        sys.stdout.write(json.dumps({"ok": False, "error": str(exc)}) + "\n")
        sys.exit(1)


if __name__ == "__main__":
    main()
