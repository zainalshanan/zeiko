#!/usr/bin/env python3
"""
Cutroom Technical QA Guardrails Worker (qa_guardrails.py).

Evaluates a rendered MP4/MOV against broadcast & social studio guardrails using
ffprobe + ffmpeg:
  - Video stream integrity (resolution, fps, codec, pixel format)
  - Audio presence & integrated loudness (ebur128 LUFS vs `--target-lufs`)
  - True peak ceiling (dBTP clipping detection)
  - Black-frame / dead-air detection (`blackdetect`)
  - Average exposure luma (`YAVG`) & saturation (`SATAVG`) via `signalstats`

Writes a clean Markdown report (`CHECK.md`) and prints a single valid JSON object
to stdout (`{ ok, status: "PASS"|"WARN"|"FAIL", checks: [...], report_md }`).
"""

from __future__ import annotations

import argparse
import json
import re
import shutil
import statistics
import subprocess
import sys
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


def probe_media(input_path: Path) -> dict:
    ffprobe = find_bin("ffprobe")
    out = subprocess.check_output(
        [
            ffprobe,
            "-v",
            "error",
            "-show_entries",
            "format=duration,bit_rate,size:stream=codec_type,codec_name,width,height,pix_fmt,r_frame_rate,sample_rate,channels",
            "-of",
            "json",
            str(input_path),
        ],
        stderr=subprocess.DEVNULL,
    )
    data = json.loads(out.decode("utf-8", errors="ignore"))
    fmt = data.get("format", {})
    streams = data.get("streams", [])
    v = next((s for s in streams if s.get("codec_type") == "video"), None)
    a = next((s for s in streams if s.get("codec_type") == "audio"), None)

    fps = 0.0
    if v and v.get("r_frame_rate"):
        try:
            n, d = str(v["r_frame_rate"]).split("/")
            fps = round(float(n) / max(1.0, float(d)), 3)
        except Exception:
            fps = 0.0

    return {
        "duration_sec": round(float(fmt.get("duration", 0.0) or 0.0), 3),
        "size_bytes": int(fmt.get("size", 0) or input_path.stat().st_size),
        "bit_rate": int(fmt.get("bit_rate", 0) or 0),
        "video": {
            "codec": v.get("codec_name"),
            "width": int(v.get("width", 0) or 0),
            "height": int(v.get("height", 0) or 0),
            "pix_fmt": v.get("pix_fmt"),
            "fps": fps,
        }
        if v
        else None,
        "audio": {
            "codec": a.get("codec_name"),
            "sample_rate": int(a.get("sample_rate", 0) or 0),
            "channels": int(a.get("channels", 0) or 0),
        }
        if a
        else None,
    }


def analyze_ebur128(input_path: Path) -> dict:
    ffmpeg = find_bin("ffmpeg")
    cmd = [
        ffmpeg,
        "-nostats",
        "-i",
        str(input_path),
        "-vn",
        "-af",
        "ebur128=peak=true",
        "-f",
        "null",
        "-",
    ]
    proc = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    text = proc.stderr.decode("utf-8", errors="ignore")

    # Parse final Summary block from ebur128
    summary_idx = text.rfind("Summary:")
    section = text[summary_idx:] if summary_idx != -1 else text

    i_match = re.search(r"I:\s*(-?[0-9]+(?:\.[0-9]+)?)\s*LUFS", section)
    lra_match = re.search(r"LRA:\s*(-?[0-9]+(?:\.[0-9]+)?)\s*LU", section)
    peak_match = re.search(r"Peak:\s*(-?[0-9]+(?:\.[0-9]+)?)\s*dBFS", section)

    return {
        "integrated_lufs": float(i_match.group(1)) if i_match else None,
        "lra_lu": float(lra_match.group(1)) if lra_match else None,
        "true_peak_dbtp": float(peak_match.group(1)) if peak_match else None,
    }


def analyze_black_and_signal(input_path: Path) -> dict:
    ffmpeg = find_bin("ffmpeg")

    # Pass 1: exact blackdetect + freezedetect (static slideshow holds >= 4.5s) + scene cut pacing in one pass
    blk_cmd = [
        ffmpeg,
        "-nostats",
        "-i",
        str(input_path),
        "-an",
        "-vf",
        "blackdetect=d=0.4:pix_th=0.10,freezedetect=n=0.0025:d=4.5,scdet=t=12.0",
        "-f",
        "null",
        "-",
    ]
    blk_proc = subprocess.run(blk_cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    blk_text = blk_proc.stderr.decode("utf-8", errors="ignore")
    black_segments = []
    for m in re.finditer(
        r"black_start:([0-9.]+)\s+black_end:([0-9.]+)\s+black_duration:([0-9.]+)",
        blk_text,
    ):
        black_segments.append(
            {
                "start_sec": round(float(m.group(1)), 3),
                "end_sec": round(float(m.group(2)), 3),
                "duration_sec": round(float(m.group(3)), 3),
            }
        )

    freeze_segments = []
    cur_freeze_start = None
    for line in blk_text.splitlines():
        ms = re.search(r"freeze_start:\s*([0-9.]+)", line)
        if ms:
            cur_freeze_start = float(ms.group(1))
            continue
        md = re.search(r"freeze_duration:\s*([0-9.]+)", line)
        if md and cur_freeze_start is not None:
            dur_f = float(md.group(1))
            freeze_segments.append(
                {
                    "start_sec": round(cur_freeze_start, 2),
                    "end_sec": round(cur_freeze_start + dur_f, 2),
                    "duration_sec": round(dur_f, 2),
                }
            )
            cur_freeze_start = None

    scene_cut_times = [
        round(float(x), 2)
        for x in re.findall(r"lavfi\.scd\.time:\s*([0-9.]+)", blk_text)
    ]

    # Pass 2: sampled signalstats (2 fps) for fast average luma & saturation
    sig_cmd = [
        ffmpeg,
        "-v",
        "info",
        "-nostats",
        "-i",
        str(input_path),
        "-an",
        "-vf",
        "fps=2,signalstats,metadata=mode=print:file=-",
        "-f",
        "null",
        "-",
    ]
    sig_proc = subprocess.run(sig_cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    sig_out = sig_proc.stdout.decode("utf-8", errors="ignore") + "\n" + sig_proc.stderr.decode("utf-8", errors="ignore")

    yavgs = [float(x) for x in re.findall(r"lavfi\.signalstats\.YAVG=([0-9.]+)", sig_out)]
    satavgs = [float(x) for x in re.findall(r"lavfi\.signalstats\.SATAVG=([0-9.]+)", sig_out)]

    return {
        "black_segments": black_segments,
        "total_black_sec": round(sum(s["duration_sec"] for s in black_segments), 3),
        "freeze_segments": freeze_segments,
        "total_freeze_sec": round(sum(s["duration_sec"] for s in freeze_segments), 2),
        "max_freeze_sec": round(max((s["duration_sec"] for s in freeze_segments), default=0.0), 2),
        "scene_cuts": len(scene_cut_times),
        "avg_luma": round(statistics.mean(yavgs), 2) if yavgs else None,
        "min_luma": round(min(yavgs), 2) if yavgs else None,
        "max_luma": round(max(yavgs), 2) if yavgs else None,
        "avg_saturation": round(statistics.mean(satavgs), 2) if satavgs else None,
        "sampled_frames": len(yavgs),
    }


def evaluate_checks(meta: dict, loud: dict, vis: dict, target_lufs: float) -> tuple[str, list[dict]]:
    checks: list[dict] = []

    # 1. Video stream check
    v = meta.get("video")
    if not v or v["width"] == 0 or v["height"] == 0:
        checks.append(
            {
                "name": "video_stream",
                "status": "FAIL",
                "measured": "missing",
                "target": ">=720p, >=24fps",
                "detail": "No valid video stream found.",
            }
        )
    else:
        min_dim = min(v["width"], v["height"])
        v_status = "PASS"
        notes = []
        if min_dim < 720:
            v_status = "WARN"
            notes.append("resolution below 720p")
        if v["fps"] < 23.5:
            v_status = "WARN"
            notes.append(f"low fps ({v['fps']})")
        if v.get("pix_fmt") and v["pix_fmt"] not in ("yuv420p", "yuv420p10le", "rgba", "bgra", "argb"):
            v_status = "WARN"
            notes.append(f"pix_fmt={v['pix_fmt']} may not play in all mobile players")
        checks.append(
            {
                "name": "video_stream",
                "status": v_status,
                "measured": f"{v['width']}x{v['height']} @ {v['fps']}fps ({v['codec']}, {v['pix_fmt']})",
                "target": ">=720p, >=24fps, yuv420p",
                "detail": "; ".join(notes) if notes else "Clean broadcast-compatible video stream.",
            }
        )

    # 2. Audio presence & loudness
    a = meta.get("audio")
    if not a:
        checks.append(
            {
                "name": "audio_stream",
                "status": "WARN",
                "measured": "none",
                "target": "present (44.1/48kHz)",
                "detail": "No audio stream present (expected only for silent visual overlays/B-roll).",
            }
        )
    else:
        checks.append(
            {
                "name": "audio_stream",
                "status": "PASS",
                "measured": f"{a['codec']} {a['sample_rate']}Hz {a['channels']}ch",
                "target": "present (44.1/48kHz)",
                "detail": "Audio track present.",
            }
        )

        lufs = loud.get("integrated_lufs")
        if lufs is None:
            checks.append(
                {
                    "name": "integrated_loudness",
                    "status": "WARN",
                    "measured": "unmeasurable",
                    "target": f"{target_lufs:.1f} LUFS (±2.5 LU)",
                    "detail": "Could not measure ebur128 integrated loudness.",
                }
            )
        else:
            diff = abs(lufs - target_lufs)
            if lufs < -50.0:
                l_status = "FAIL"
                l_detail = "Audio track is effectively silent (<-50 LUFS)."
            elif diff <= 2.5:
                l_status = "PASS"
                l_detail = f"Within ±2.5 LU of target ({target_lufs:.1f} LUFS)."
            elif diff <= 5.0:
                l_status = "WARN"
                l_detail = f"Drifts {lufs - target_lufs:+.1f} LU from target; consider loudnorm."
            else:
                l_status = "FAIL"
                l_detail = f"Out of range ({lufs - target_lufs:+.1f} LU from {target_lufs:.1f} LUFS)."
            checks.append(
                {
                    "name": "integrated_loudness",
                    "status": l_status,
                    "measured": f"{lufs:.1f} LUFS",
                    "target": f"{target_lufs:.1f} LUFS (±2.5 LU)",
                    "detail": l_detail,
                }
            )

        peak = loud.get("true_peak_dbtp")
        if peak is not None:
            if peak <= -1.0:
                p_status = "PASS"
                p_detail = "Safe true-peak headroom (<= -1.0 dBTP)."
            elif peak <= -0.1:
                p_status = "WARN"
                p_detail = "True peak slightly hot (> -1.0 dBTP); add -1 dBTP limiter for social re-encode safety."
            else:
                p_status = "FAIL"
                p_detail = "True peak clipping risk (> -0.1 dBTP)."
            checks.append(
                {
                    "name": "true_peak",
                    "status": p_status,
                    "measured": f"{peak:.2f} dBTP",
                    "target": "<= -1.0 dBTP",
                    "detail": p_detail,
                }
            )

    # 3. Black frames
    dur = max(0.1, float(meta.get("duration_sec", 0.0)))
    total_black = float(vis.get("total_black_sec", 0.0))
    n_blk = len(vis.get("black_segments", []))
    if n_blk == 0:
        b_status = "PASS"
        b_detail = "No black dead-air intervals (>=0.4s) detected."
    elif total_black <= 1.5 and (total_black / dur) <= 0.15:
        b_status = "WARN"
        b_detail = f"{n_blk} black interval(s) totaling {total_black:.2f}s."
    else:
        b_status = "FAIL"
        b_detail = f"Excessive black screen: {n_blk} interval(s) totaling {total_black:.2f}s."
    checks.append(
        {
            "name": "black_frames",
            "status": b_status,
            "measured": f"{n_blk} segments ({total_black:.2f}s)",
            "target": "0 segments >= 0.4s",
            "detail": b_detail,
        }
    )

    # 4. Exposure / Average Luma
    avg_y = vis.get("avg_luma")
    if avg_y is not None:
        if 30.0 <= avg_y <= 225.0:
            y_status = "PASS"
            y_detail = "Balanced luminance range."
        elif 16.0 <= avg_y < 30.0 or 225.0 < avg_y <= 240.0:
            y_status = "WARN"
            y_detail = "Dark-theme or very bright frame average; verify legibility on mobile screens."
        else:
            y_status = "FAIL"
            y_detail = "Extreme under-exposure or blown-out white frames."
        checks.append(
            {
                "name": "exposure_luma",
                "status": y_status,
                "measured": f"YAVG={avg_y:.1f} (range {vis.get('min_luma')}-{vis.get('max_luma')})",
                "target": "30 - 225 (8-bit luma)",
                "detail": y_detail,
            }
        )

    # 5. Color Saturation
    avg_sat = vis.get("avg_saturation")
    if avg_sat is not None:
        if avg_sat <= 160.0:
            s_status = "PASS"
            s_detail = "Clean chroma saturation within broadcast gamut."
        else:
            s_status = "WARN"
            s_detail = "Very high average saturation; check for chroma clipping."
        checks.append(
            {
                "name": "color_saturation",
                "status": s_status,
                "measured": f"SATAVG={avg_sat:.1f}",
                "target": "<= 160.0",
                "detail": s_detail,
            }
        )

    # 6. Motion Activity / Static-Hold ("Slideshow") Check
    freeze_segs = vis.get("freeze_segments", [])
    total_freeze = float(vis.get("total_freeze_sec", 0.0))
    max_freeze = float(vis.get("max_freeze_sec", 0.0))
    freeze_pct = (total_freeze / dur) * 100.0
    if max_freeze < 6.0 and freeze_pct < 15.0:
        m_status = "PASS"
        m_detail = "Continuous motion — no prolonged static slideshow holds detected."
    else:
        m_status = "WARN"
        examples = ", ".join(
            f"{s['start_sec']:.1f}s-{s['end_sec']:.1f}s ({s['duration_sec']:.1f}s)"
            for s in freeze_segs[:3]
        )
        m_detail = f"Static hold(s) detected ({examples}) — add camera motion, secondary animation, or a beat shift every 3–6s."
    checks.append(
        {
            "name": "motion_activity",
            "status": m_status,
            "measured": f"{len(freeze_segs)} holds ({total_freeze:.1f}s / {freeze_pct:.0f}%, max {max_freeze:.1f}s)",
            "target": "max hold <6s, <15% static",
            "detail": m_detail,
        }
    )

    # 7. Pacing Rhythm (Scene Cut Density)
    cuts = int(vis.get("scene_cuts", 0))
    avg_sec_per_cut = dur / max(1, cuts + 1)
    if dur <= 20.0 or avg_sec_per_cut <= 18.0:
        r_status = "PASS"
        r_detail = f"Visual rhythm averages {avg_sec_per_cut:.1f}s per visual change."
    else:
        r_status = "WARN"
        r_detail = f"Slow visual pacing ({avg_sec_per_cut:.1f}s per scene change); add camera zoom-ins, macro cutaways, or beat transitions."
    checks.append(
        {
            "name": "pacing_rhythm",
            "status": r_status,
            "measured": f"{cuts} scene changes (avg {avg_sec_per_cut:.1f}s/beat)",
            "target": "visual shift every 3–12s",
            "detail": r_detail,
        }
    )

    statuses = {c["status"] for c in checks}
    overall = "FAIL" if "FAIL" in statuses else ("WARN" if "WARN" in statuses else "PASS")
    return overall, checks


def render_markdown(input_path: Path, overall: str, meta: dict, checks: list[dict], target_lufs: float) -> str:
    v = meta.get("video") or {}
    a = meta.get("audio") or {}
    lines = [
        f"# Cutroom QA Check — `{overall}`",
        "",
        f"- **File**: `{input_path.name}`",
        f"- **Duration**: `{meta['duration_sec']:.2f}s`",
        f"- **Size**: `{meta['size_bytes'] / (1024 * 1024):.2f} MB`",
        f"- **Video**: `{v.get('width', 0)}x{v.get('height', 0)} @ {v.get('fps', 0)}fps ({v.get('codec', 'none')}, {v.get('pix_fmt', 'n/a')})`"
        if v
        else "- **Video**: `none`",
        f"- **Audio**: `{a.get('codec', 'none')} {a.get('sample_rate', 0)}Hz {a.get('channels', 0)}ch`"
        if a
        else "- **Audio**: `none`",
        f"- **Target Loudness**: `{target_lufs:.1f} LUFS`",
        "",
        "## Guardrail Checks",
        "",
        "| Check | Status | Measured | Target | Notes |",
        "|-------|--------|----------|--------|-------|",
    ]
    for c in checks:
        lines.append(
            f"| `{c['name']}` | **{c['status']}** | {c['measured']} | {c['target']} | {c['detail']} |"
        )
    lines.append("")
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser(description="Cutroom technical QA guardrails checker.")
    parser.add_argument("--input", required=True, help="Path to MP4/MOV video to inspect.")
    parser.add_argument("--out-md", default="", help="Output path for CHECK.md report.")
    parser.add_argument("--target-lufs", type=float, default=-14.0, help="Target integrated loudness in LUFS (default: -14.0).")
    args = parser.parse_args()

    try:
        in_path = Path(strip_win_prefix(args.input)).resolve()
        if not in_path.exists():
            raise FileNotFoundError(f"Input video not found: {in_path}")

        meta = probe_media(in_path)
        loud = analyze_ebur128(in_path) if meta.get("audio") else {}
        vis = analyze_black_and_signal(in_path) if meta.get("video") else {}
        overall, checks = evaluate_checks(meta, loud, vis, float(args.target_lufs))

        out_md = (
            Path(strip_win_prefix(args.out_md)).resolve()
            if args.out_md
            else in_path.parent / "CHECK.md"
        )
        out_md.parent.mkdir(parents=True, exist_ok=True)
        out_md.write_text(render_markdown(in_path, overall, meta, checks, float(args.target_lufs)), encoding="utf-8")

        sys.stdout.write(
            json.dumps(
                {
                    "ok": True,
                    "status": overall,
                    "checks": checks,
                    "report_md": str(out_md),
                }
            )
            + "\n"
        )
    except Exception as exc:
        sys.stdout.write(
            json.dumps(
                {
                    "ok": False,
                    "status": "FAIL",
                    "checks": [],
                    "report_md": None,
                    "error": str(exc),
                }
            )
            + "\n"
        )
        sys.exit(1)


if __name__ == "__main__":
    main()
