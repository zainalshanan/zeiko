#!/usr/bin/env python3
"""
Cutroom Audio Envelope Extractor (audio_envelope.py).

Extracts deterministic per-frame normalized `[rms, bass, peak]` values (0.0..1.0) from any audio/video
file via FFmpeg PCM decoding (zero extra Python dependencies) so HTML/SVG/Canvas/Three.js scenes can
drive audio-reactive waveforms, kinetic type punch, glows, and camera moves synced to speech or beats.
"""

from __future__ import annotations

import argparse
import array
import json
import math
import subprocess
import sys
from pathlib import Path

from qa_guardrails import find_bin, strip_win_prefix


def decode_mono_pcm(input_path: Path, sample_rate: int = 16000, lowpass_hz: int | None = None) -> array.array:
    ffmpeg = find_bin("ffmpeg")
    cmd = [ffmpeg, "-v", "error", "-i", str(input_path), "-vn"]
    if lowpass_hz:
        cmd += ["-af", f"lowpass=f={lowpass_hz}"]
    cmd += ["-ac", "1", "-ar", str(sample_rate), "-f", "f32le", "-"]
    proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if proc.returncode != 0:
        raise RuntimeError(proc.stderr.decode("utf-8", errors="ignore").strip() or "FFmpeg PCM decode failed")
    buf = array.array("f")
    buf.frombytes(proc.stdout)
    if sys.byteorder == "big":
        buf.byteswap()
    return buf


def main() -> None:
    parser = argparse.ArgumentParser(description="Extract per-frame audio energy envelope (rms, bass, peak).")
    parser.add_argument("--input", required=True)
    parser.add_argument("--out-json", required=True)
    parser.add_argument("--fps", type=int, default=30)
    args = parser.parse_args()

    try:
        in_path = Path(strip_win_prefix(args.input)).resolve()
        if not in_path.exists():
            raise FileNotFoundError(f"Audio/video input not found: {in_path}")
        out_json = Path(strip_win_prefix(args.out_json)).resolve()
        out_json.parent.mkdir(parents=True, exist_ok=True)

        fps = max(1, min(120, int(args.fps)))
        sr = 16000
        full = decode_mono_pcm(in_path, sample_rate=sr)
        bass = decode_mono_pcm(in_path, sample_rate=sr, lowpass_hz=180)
        n = min(len(full), len(bass))
        if n == 0:
            raise RuntimeError("Decoded audio contains 0 samples")

        spf = max(1, int(round(sr / fps)))
        total_frames = max(1, int(math.ceil(n / spf)))

        raw_rms: list[float] = []
        raw_bass: list[float] = []
        raw_peak: list[float] = []

        for f in range(total_frames):
            s0 = f * spf
            s1 = min(n, s0 + spf)
            count = max(1, s1 - s0)
            sum_sq = 0.0
            bass_sq = 0.0
            pk = 0.0
            for i in range(s0, s1):
                v = full[i]
                av = abs(v)
                if av > pk:
                    pk = av
                sum_sq += v * v
                bv = bass[i]
                bass_sq += bv * bv
            raw_rms.append(math.sqrt(sum_sq / count))
            raw_bass.append(math.sqrt(bass_sq / count))
            raw_peak.append(pk)

        max_rms = max(raw_rms) or 1e-6
        max_bass = max(raw_bass) or 1e-6
        max_peak = max(raw_peak) or 1e-6

        frames = [
            [
                round(raw_rms[i] / max_rms, 3),
                round(raw_bass[i] / max_bass, 3),
                round(raw_peak[i] / max_peak, 3),
            ]
            for i in range(total_frames)
        ]

        # Highlight top accent peaks (at least 0.35s apart) for easy cue placement
        min_gap = max(1, int(round(fps * 0.35)))
        accent_times_sec: list[float] = []
        last_peak_f = -min_gap
        for i, row in enumerate(frames):
            if row[0] >= 0.78 and (i - last_peak_f) >= min_gap:
                accent_times_sec.append(round(i / fps, 3))
                last_peak_f = i

        payload = {
            "source": in_path.name,
            "fps": fps,
            "duration_sec": round(n / sr, 3),
            "frame_count": total_frames,
            "columns": ["rms", "bass", "peak"],
            "frames": frames,
            "accent_times_sec": accent_times_sec[:120],
        }
        out_json.write_text(json.dumps(payload), encoding="utf-8")

        sys.stdout.write(
            json.dumps(
                {
                    "ok": True,
                    "out_json": str(out_json),
                    "fps": fps,
                    "duration_sec": payload["duration_sec"],
                    "frame_count": total_frames,
                    "accent_count": len(accent_times_sec),
                    "sample_accents_sec": accent_times_sec[:12],
                }
            )
            + "\n"
        )
    except Exception as exc:
        sys.stdout.write(json.dumps({"ok": False, "error": str(exc)}) + "\n")
        sys.exit(1)


if __name__ == "__main__":
    main()
