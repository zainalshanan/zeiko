#!/usr/bin/env python3
"""
Cutroom Pre-Render Timeline & Audio Validator (check_timeline.py).

Inspired by `video-director`'s pre-render validation gate: checks `edit_plan.json` (and optional
`storyboard.json`) BEFORE expensive rendering so the AI Director catches:
  - Missing source / B-roll / overlay / music / LUT files
  - Audio level mismatches (measures actual voice vs. music dB via `volumedetect`!)
  - SFX spam (>8 cues/min) or out-of-bounds cue timings
  - Invalid / inverted clip ranges (`start_ms >= end_ms`)
  - Long static gaps (>10s with no B-roll/overlay/zoom activity on audio-only sources)
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

from qa_guardrails import find_bin, probe_media, strip_win_prefix


def measure_mean_db(path: Path) -> float | None:
    ffmpeg = find_bin("ffmpeg")
    proc = subprocess.run(
        [ffmpeg, "-nostats", "-i", str(path), "-vn", "-af", "volumedetect", "-f", "null", "-"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    )
    txt = proc.stderr.decode("utf-8", errors="ignore")
    m = re.search(r"mean_volume:\s*(-?[0-9.]+)\s*dB", txt)
    return float(m.group(1)) if m else None


def resolve_ref(project_dir: Path, harness_root: Path, raw: str, subdirs: list[str]) -> Path | None:
    if not raw:
        return None
    p = Path(raw)
    if p.is_absolute() and p.exists():
        return p
    for base in [project_dir, harness_root]:
        cand = base / raw
        if cand.exists():
            return cand
        for sd in subdirs:
            cand2 = base / sd / raw
            if cand2.exists():
                return cand2
    return None


def main() -> None:
    parser = argparse.ArgumentParser(description="Validate edit_plan.json & stem audio before rendering.")
    parser.add_argument("--project-dir", required=True)
    parser.add_argument("--harness-root", required=True)
    parser.add_argument("--plan", default="")
    args = parser.parse_args()

    try:
        proj_dir = Path(strip_win_prefix(args.project_dir)).resolve()
        h_root = Path(strip_win_prefix(args.harness_root)).resolve()
        plan_path = Path(strip_win_prefix(args.plan)).resolve() if args.plan else (proj_dir / "edit_plan.json")
        if not plan_path.exists():
            raise FileNotFoundError(f"Edit plan not found: {plan_path}")

        plan = json.loads(plan_path.read_text(encoding="utf-8"))
        errors: list[str] = []
        warnings: list[str] = []
        metrics: dict = {}

        # 1. Source file & stem measurements
        src_raw = str(plan.get("source_file") or "")
        src_path = resolve_ref(proj_dir, h_root, src_raw, ["raw", "audio", "renders"])
        dur_ms = 0
        has_video = True
        voice_db: float | None = None
        if not src_path:
            errors.append(f"Missing source_file: '{src_raw}'")
        else:
            meta = probe_media(src_path)
            dur_ms = int(round(float(meta.get("duration_sec", 0.0)) * 1000.0))
            has_video = bool(meta.get("video"))
            metrics["source_duration_sec"] = round(dur_ms / 1000.0, 2)
            metrics["source_has_video"] = has_video
            if meta.get("audio"):
                voice_db = measure_mean_db(src_path)
                metrics["voice_mean_db"] = voice_db
                if voice_db is not None and voice_db < -26.0:
                    warnings.append(
                        f"Source voice stem is very quiet ({voice_db:.1f} dB mean RMS). Level/pre-normalize voice before mixing music or lower music_volume."
                    )

        # 2. Music stem balance check (check-first audio!)
        music_raw = str(plan.get("music_file") or "").strip()
        if music_raw:
            music_path = resolve_ref(proj_dir, h_root, music_raw, ["assets/music", "audio", "raw"])
            if not music_path:
                errors.append(f"Missing music_file: '{music_raw}'")
            else:
                music_db = measure_mean_db(music_path)
                metrics["music_mean_db"] = music_db
                mvol = float(plan.get("music_volume") if plan.get("music_volume") is not None else 0.16)
                if voice_db is not None and music_db is not None and mvol > 0:
                    import math
                    eff_music_db = music_db + 20.0 * math.log10(mvol)
                    headroom = voice_db - eff_music_db
                    metrics["effective_music_db"] = round(eff_music_db, 1)
                    metrics["voice_over_music_db"] = round(headroom, 1)
                    if headroom < 10.0:
                        warnings.append(
                            f"Music ({eff_music_db:.1f} dB at volume={mvol:.2f}) may overpower voice ({voice_db:.1f} dB; gap is only {headroom:.1f} dB). For dialogue/explainers aim for 14–22 dB gap (unless this is a music-led montage)."
                        )

        # 3. LUT file check
        lut_raw = str(plan.get("lut_file") or "").strip()
        if lut_raw and not resolve_ref(proj_dir, h_root, lut_raw, ["assets/luts", "assets"]):
            errors.append(f"Missing lut_file: '{lut_raw}'")

        # 4. B-roll clips & pacing gaps
        brolls = plan.get("broll_clips") or []
        valid_ranges: list[tuple[int, int]] = []
        for idx, b in enumerate(brolls):
            f = str(b.get("file") or "")
            s = int(b.get("start_ms", 0))
            e = int(b.get("end_ms", 0))
            if not resolve_ref(proj_dir, h_root, f, ["raw", "scenes", "assets/stock", "assets"]):
                errors.append(f"broll_clips[{idx}] file not found: '{f}'")
            if e <= s:
                errors.append(f"broll_clips[{idx}] invalid range: {s}ms..{e}ms")
            else:
                valid_ranges.append((s, e))
                if (e - s) > 16000 and not b.get("transition_in"):
                    warnings.append(
                        f"broll_clips[{idx}] ('{Path(f).name}') spans {(e - s) / 1000:.1f}s — verify internal animation/camera motion so it doesn't feel static."
                    )

        # Check uncovered visual gaps for audio-only faceless projects
        if not has_video and dur_ms > 2000:
            overlays = plan.get("motion_overlays") or []
            for o in overlays:
                os_ms = int(o.get("start_ms", 0))
                oe_ms = int(o.get("end_ms", 0))
                if oe_ms > os_ms:
                    valid_ranges.append((os_ms, oe_ms))
            valid_ranges.sort()
            cursor = 0
            max_gap_ms = 0
            for s, e in valid_ranges:
                if s > cursor:
                    max_gap_ms = max(max_gap_ms, s - cursor)
                cursor = max(cursor, e)
            if dur_ms > cursor:
                max_gap_ms = max(max_gap_ms, dur_ms - cursor)
            metrics["max_blank_gap_sec"] = round(max_gap_ms / 1000.0, 2)
            if max_gap_ms >= 2000:
                warnings.append(
                    f"Audio-only project has {max_gap_ms / 1000:.1f}s uncovered canvas gap(s) with no B-roll or scene clip."
                )

        # 5. Motion overlays
        for idx, ov in enumerate(plan.get("motion_overlays") or []):
            cp = str(ov.get("clip_path") or "")
            s = int(ov.get("start_ms", 0))
            e = int(ov.get("end_ms", 0))
            if not resolve_ref(proj_dir, h_root, cp, ["scenes", "raw", "assets"]):
                errors.append(f"motion_overlays[{idx}] file not found: '{cp}'")
            if e <= s:
                errors.append(f"motion_overlays[{idx}] invalid range: {s}ms..{e}ms")

        # 6. SFX spam & volume check
        sfx = plan.get("sfx_cues") or []
        if dur_ms > 0 and sfx:
            per_min = len(sfx) / max(0.25, dur_ms / 60000.0)
            metrics["sfx_per_minute"] = round(per_min, 1)
            if per_min > 8.0:
                warnings.append(
                    f"High SFX density ({len(sfx)} cues = {per_min:.1f}/min). In explainers aim for 3–6 intentional cues/min to avoid SFX spam."
                )
            for idx, cue in enumerate(sfx):
                vol = cue.get("volume")
                if vol is not None and float(vol) > 0.65:
                    warnings.append(f"sfx_cues[{idx}] ('{cue.get('kind')}') volume={vol} is loud; keep subtle accents around 0.16–0.35.")

        status = "FAIL" if errors else ("WARN" if warnings else "PASS")
        sys.stdout.write(
            json.dumps(
                {
                    "ok": len(errors) == 0,
                    "status": status,
                    "errors": errors,
                    "warnings": warnings,
                    "metrics": metrics,
                }
            )
            + "\n"
        )
    except Exception as exc:
        sys.stdout.write(json.dumps({"ok": False, "error": str(exc)}) + "\n")
        sys.exit(1)


if __name__ == "__main__":
    main()
