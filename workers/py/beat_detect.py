#!/usr/bin/env python3
"""
Cutroom Musical Beat & Drop Detector (beat_detect.py).

Decodes any audio/video file to 22050 Hz mono float32 PCM via ffmpeg and uses
numpy (with optional scipy acceleration) to compute:
  - Spectral-flux onset envelope
  - Estimated BPM (60-180)
  - Beat & downbeat timestamps
  - Hardest musical drop (`best_drop_sec`)
  - Strongest `--section-sec` window (`best_section_start_sec`)
  - Optional dark-studio energy/beat visualization PNG (`--out-png`)

Prints a single valid JSON object to stdout; diagnostics go to stderr.
"""

from __future__ import annotations

import argparse
import json
import math
import shutil
import struct
import subprocess
import sys
import zlib
from pathlib import Path

import numpy as np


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


def decode_mono_float32(input_path: Path, sr: int = 22050) -> np.ndarray:
    ffmpeg = find_bin("ffmpeg")
    cmd = [
        ffmpeg,
        "-v",
        "error",
        "-i",
        str(input_path),
        "-vn",
        "-ac",
        "1",
        "-ar",
        str(sr),
        "-f",
        "f32le",
        "pipe:1",
    ]
    proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if proc.returncode != 0:
        err = proc.stderr.decode("utf-8", errors="ignore").strip()
        raise RuntimeError(f"ffmpeg decode failed: {err[-400:]}")
    samples = np.frombuffer(proc.stdout, dtype=np.float32)
    if samples.size < sr // 2:
        raise RuntimeError("Audio stream is empty or shorter than 0.5s.")
    return samples


def smooth_1d(arr: np.ndarray, radius: int) -> np.ndarray:
    if radius <= 0 or arr.size < 3:
        return arr.copy()
    try:
        from scipy.ndimage import uniform_filter1d  # type: ignore

        return uniform_filter1d(arr, size=2 * radius + 1, mode="nearest")
    except Exception:
        k = 2 * radius + 1
        padded = np.pad(arr, (radius, radius), mode="edge")
        csum = np.cumsum(np.insert(padded, 0, 0.0))
        return (csum[k:] - csum[:-k]) / float(k)


def compute_features(
    samples: np.ndarray, sr: int = 22050, n_fft: int = 1024, hop: int = 512
) -> tuple[np.ndarray, np.ndarray, np.ndarray, float]:
    n_frames = 1 + (len(samples) - n_fft) // hop
    if n_frames < 4:
        raise RuntimeError("Audio too short for spectral analysis.")

    # Vectorized framing via stride_tricks
    stride = samples.strides[0]
    frames = np.lib.stride_tricks.as_strided(
        samples,
        shape=(n_frames, n_fft),
        strides=(hop * stride, stride),
    )

    rms = np.sqrt(np.mean(frames * frames, axis=1) + 1e-12)
    window = np.hanning(n_fft).astype(np.float32)
    spec = np.abs(np.fft.rfft(frames * window[None, :], axis=1))
    log_spec = np.log1p(10.0 * spec)

    # Positive spectral flux onset envelope
    diff = np.diff(log_spec, axis=0, prepend=log_spec[:1])
    flux = np.mean(np.maximum(0.0, diff), axis=1)
    # Subtract local moving average for crisp transients
    local_bg = smooth_1d(flux, radius=6)
    onset = np.maximum(0.0, flux - local_bg * 0.85)
    onset_max = float(np.max(onset)) if onset.size else 1.0
    if onset_max > 1e-9:
        onset = onset / onset_max

    # Low-frequency band energy (20-200 Hz) to detect kicks & bass drops
    freqs = np.fft.rfftfreq(n_fft, d=1.0 / sr)
    low_mask = (freqs >= 25.0) & (freqs <= 200.0)
    low_energy = np.mean(spec[:, low_mask], axis=1) if np.any(low_mask) else rms.copy()
    low_max = float(np.max(low_energy)) if low_energy.size else 1.0
    if low_max > 1e-9:
        low_energy = low_energy / low_max

    frame_rate = sr / float(hop)
    return onset, rms, low_energy, frame_rate


def estimate_bpm(onset: np.ndarray, frame_rate: float, min_bpm: float = 60.0, max_bpm: float = 180.0) -> float:
    x = onset - np.mean(onset)
    n = len(x)
    n_fft = 1 << int(math.ceil(math.log2(max(2, 2 * n))))
    ft = np.fft.rfft(x, n=n_fft)
    ac = np.fft.irfft(ft * np.conj(ft), n=n_fft)[:n]
    if ac[0] > 0:
        ac = ac / ac[0]

    min_lag = max(1, int(round(frame_rate * 60.0 / max_bpm)))
    max_lag = min(n - 1, int(round(frame_rate * 60.0 / min_bpm)))
    if max_lag <= min_lag:
        return 120.0

    lags = np.arange(min_lag, max_lag + 1)
    bpms = 60.0 * frame_rate / lags
    # Gentle log-normal perceptual prior centered around 118 BPM to resolve half/double-time
    prior = np.exp(-0.5 * ((np.log2(bpms / 118.0)) / 0.65) ** 2)
    scores = ac[lags] * (0.55 + 0.45 * prior)

    # Harmonic reinforcement (include 2x lag = 2 beats)
    for idx, lag in enumerate(lags):
        if 2 * lag < n:
            scores[idx] += 0.25 * ac[2 * lag] * (0.55 + 0.45 * prior[idx])

    best_idx = int(np.argmax(scores))
    best_lag = float(lags[best_idx])

    # Parabolic interpolation around best_lag for sub-frame precision
    if 0 < best_idx < len(scores) - 1:
        y0, y1, y2 = scores[best_idx - 1], scores[best_idx], scores[best_idx + 1]
        denom = (y0 - 2.0 * y1 + y2)
        if abs(denom) > 1e-12:
            delta = 0.5 * (y0 - y2) / denom
            if -0.5 <= delta <= 0.5:
                best_lag += delta

    bpm = 60.0 * frame_rate / best_lag
    while bpm < min_bpm:
        bpm *= 2.0
    while bpm > max_bpm:
        bpm *= 0.5
    return round(float(bpm), 2)


def track_beats(
    onset: np.ndarray, low_energy: np.ndarray, frame_rate: float, bpm: float
) -> tuple[list[float], list[float]]:
    n = len(onset)
    period = frame_rate * 60.0 / bpm
    if period < 2.0 or n < 4:
        return [], []

    # Dynamic programming beat tracker (Ellis 2007 style)
    tightness = 60.0
    cumscore = np.zeros(n, dtype=np.float64)
    backlink = np.full(n, -1, dtype=np.int32)
    combined = 0.72 * onset + 0.28 * low_energy

    win_lo = max(1, int(round(period * 0.5)))
    win_hi = max(win_lo + 1, int(round(period * 1.5)))
    offsets = np.arange(win_lo, win_hi + 1)
    tx_penalty = -tightness * (np.log(offsets / period) ** 2)

    for i in range(n):
        lo = i - win_hi
        hi = i - win_lo
        if hi < 0:
            cumscore[i] = combined[i]
            continue
        start_k = max(0, lo)
        end_k = hi + 1
        prev_slice = cumscore[start_k:end_k]
        # Corresponding offset indices
        off_start = i - (end_k - 1) - win_lo
        off_end = i - start_k - win_lo + 1
        pen = tx_penalty[off_start:off_end][::-1]
        candidates = prev_slice + pen
        best_rel = int(np.argmax(candidates))
        best_prev = start_k + best_rel
        if candidates[best_rel] > 0:
            cumscore[i] = combined[i] + candidates[best_rel]
            backlink[i] = best_prev
        else:
            cumscore[i] = combined[i]

    # Backtrack from the highest-scoring beat in the final beat window
    tail_start = max(0, n - int(round(period * 2.0)))
    cur = tail_start + int(np.argmax(cumscore[tail_start:]))
    beat_frames = []
    while cur >= 0:
        beat_frames.append(cur)
        cur = int(backlink[cur])
    beat_frames.reverse()

    beats = [round(f / frame_rate, 3) for f in beat_frames]

    # Determine downbeat phase (0..3) by strongest low-end + onset energy
    if len(beat_frames) >= 4:
        phase_scores = []
        for p in range(4):
            idxs = beat_frames[p::4]
            score = float(np.mean(0.5 * onset[idxs] + 0.5 * low_energy[idxs]))
            phase_scores.append(score)
        best_phase = int(np.argmax(phase_scores))
        downbeats = [beats[i] for i in range(best_phase, len(beats), 4)]
    else:
        downbeats = beats[:1]

    return beats, downbeats


def find_drop_and_section(
    rms: np.ndarray,
    low_energy: np.ndarray,
    onset: np.ndarray,
    frame_rate: float,
    duration_sec: float,
    section_sec: float,
    beats: list[float],
) -> tuple[float, float]:
    n = len(rms)
    rms_norm = rms / (float(np.max(rms)) + 1e-9)
    energy = 0.65 * rms_norm + 0.35 * low_energy
    energy_smooth = smooth_1d(energy, radius=max(1, int(frame_rate * 0.4)))

    # Hardest drop: largest positive jump between 4s post-window and 4s pre-window
    win_f = max(4, int(round(frame_rate * 3.5)))
    margin = max(win_f, int(round(frame_rate * 2.0)))
    if n > 2 * margin + 4:
        csum = np.cumsum(np.insert(energy_smooth, 0, 0.0))
        best_score = -1e9
        best_idx = margin
        for i in range(margin, n - margin):
            pre = (csum[i] - csum[i - win_f]) / win_f
            post = (csum[i + win_f] - csum[i]) / win_f
            jump = (post - pre) * (0.4 + 0.6 * post)
            if jump > best_score:
                best_score = jump
                best_idx = i
        drop_sec = best_idx / frame_rate
    else:
        drop_sec = float(np.argmax(energy_smooth)) / frame_rate

    # Snap drop to nearest beat within +/- 0.35s for crisp editing
    if beats:
        nearest = min(beats, key=lambda b: abs(b - drop_sec))
        if abs(nearest - drop_sec) <= 0.35:
            drop_sec = nearest
    drop_sec = round(max(0.0, min(duration_sec, drop_sec)), 3)

    # Best section window of length `section_sec`
    sec_frames = int(round(section_sec * frame_rate))
    if sec_frames >= n or duration_sec <= section_sec:
        best_section_start = 0.0
    else:
        section_signal = 0.7 * energy_smooth + 0.3 * smooth_1d(onset, radius=max(1, int(frame_rate * 0.5)))
        csum = np.cumsum(np.insert(section_signal, 0, 0.0))
        window_sums = (csum[sec_frames:] - csum[:-sec_frames]) / sec_frames
        # Slight bonus if the window contains the drop in its first half
        drop_frame = int(round(drop_sec * frame_rate))
        starts = np.arange(len(window_sums))
        contains_drop = (starts <= drop_frame) & (drop_frame <= starts + int(sec_frames * 0.65))
        window_scores = window_sums + np.where(contains_drop, 0.08 * np.max(window_sums), 0.0)
        best_start_frame = int(np.argmax(window_scores))
        best_section_start = best_start_frame / frame_rate
        if beats:
            nearest_b = min(beats, key=lambda b: abs(b - best_section_start))
            if abs(nearest_b - best_section_start) <= 0.5 and nearest_b + section_sec <= duration_sec:
                best_section_start = nearest_b
        best_section_start = round(max(0.0, min(duration_sec - section_sec, best_section_start)), 3)

    return drop_sec, best_section_start


def write_png_rgb(path: Path, width: int, height: int, rgb: np.ndarray) -> None:
    """Pure-Python + numpy PNG writer (zero Pillow dependency required)."""
    raw_rows = b"".join(b"\x00" + rgb[y].tobytes() for y in range(height))
    compressed = zlib.compress(raw_rows, level=6)

    def chunk(tag: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    png_bytes = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", compressed) + chunk(b"IEND", b"")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(png_bytes)


def render_energy_png(
    out_png: Path,
    rms: np.ndarray,
    frame_rate: float,
    duration_sec: float,
    bpm: float,
    beats: list[float],
    downbeats: list[float],
    drop_sec: float,
    section_start: float,
    section_sec: float,
) -> str:
    w, h = 1200, 360
    pad_l, pad_r, pad_t, pad_b = 48, 28, 48, 40
    plot_w = w - pad_l - pad_r
    plot_h = h - pad_t - pad_b

    canvas = np.zeros((h, w, 3), dtype=np.uint8)
    canvas[:, :] = (11, 14, 22)  # Dark studio background
    canvas[pad_t : h - pad_b, pad_l : w - pad_r] = (17, 22, 34)

    # Highlight best section window
    if duration_sec > 0:
        x0 = pad_l + int(round((section_start / duration_sec) * plot_w))
        x1 = pad_l + int(round((min(duration_sec, section_start + section_sec) / duration_sec) * plot_w))
        x0, x1 = max(pad_l, x0), min(w - pad_r, x1)
        if x1 > x0:
            canvas[pad_t : h - pad_b, x0:x1] = (24, 44, 62)

    # Subtle gridlines
    for frac in (0.25, 0.5, 0.75):
        gy = pad_t + int(round(frac * plot_h))
        canvas[gy : gy + 1, pad_l : w - pad_r] = (32, 40, 58)

    # Beat ticks (bottom) & downbeats (subtle vertical guides)
    if duration_sec > 0:
        for b in beats:
            bx = pad_l + int(round((b / duration_sec) * (plot_w - 1)))
            if pad_l <= bx < w - pad_r:
                canvas[h - pad_b - 10 : h - pad_b, bx : bx + 1] = (90, 120, 165)
        for db in downbeats:
            dx = pad_l + int(round((db / duration_sec) * (plot_w - 1)))
            if pad_l <= dx < w - pad_r:
                canvas[pad_t : h - pad_b, dx : dx + 1] = (42, 54, 78)

    # Resample RMS curve to plot_w
    rms_norm = smooth_1d(rms, radius=max(1, int(frame_rate * 0.15)))
    rms_norm = rms_norm / (float(np.max(rms_norm)) + 1e-9)
    xs = np.linspace(0, len(rms_norm) - 1, plot_w)
    vals = np.interp(xs, np.arange(len(rms_norm)), rms_norm)

    for px in range(plot_w):
        bar_h = int(round(vals[px] * (plot_h - 12)))
        y_top = (h - pad_b) - bar_h
        y_bot = h - pad_b
        canvas[y_top:y_bot, pad_l + px] = (56, 189, 248)  # Cyan energy fill
        if y_top > pad_t:
            canvas[max(pad_t, y_top - 2) : y_top + 1, pad_l + px] = (186, 230, 253)

    # Drop marker (vivid coral-red vertical line)
    if duration_sec > 0:
        drop_x = pad_l + int(round((drop_sec / duration_sec) * (plot_w - 1)))
        drop_x = max(pad_l, min(w - pad_r - 2, drop_x))
        canvas[pad_t : h - pad_b, drop_x : drop_x + 3] = (244, 63, 94)

    # Border around plot area
    canvas[pad_t : pad_t + 1, pad_l : w - pad_r] = (55, 68, 92)
    canvas[h - pad_b : h - pad_b + 1, pad_l : w - pad_r] = (55, 68, 92)

    try:
        from PIL import Image, ImageDraw  # type: ignore

        img = Image.fromarray(canvas, mode="RGB")
        draw = ImageDraw.Draw(img)
        header = (
            f"BPM: {bpm:.1f}   |   Duration: {duration_sec:.1f}s   |   "
            f"Drop: {drop_sec:.2f}s (red)   |   Best {section_sec:.0f}s Section: {section_start:.1f}s-{min(duration_sec, section_start + section_sec):.1f}s"
        )
        draw.text((pad_l, 16), header, fill=(235, 242, 255))
        draw.text((pad_l, h - 26), "0.0s", fill=(150, 165, 190))
        draw.text((w - pad_r - 48, h - 26), f"{duration_sec:.1f}s", fill=(150, 165, 190))
        out_png.parent.mkdir(parents=True, exist_ok=True)
        img.save(str(out_png), format="PNG")
    except Exception:
        write_png_rgb(out_png, w, h, canvas)

    return str(out_png)


def main() -> None:
    parser = argparse.ArgumentParser(description="Cutroom beat & musical drop detector.")
    parser.add_argument("--input", required=True, help="Path to audio or video file.")
    parser.add_argument("--out-json", default="", help="Output beats.json path.")
    parser.add_argument("--out-png", default="", help="Optional output energy.png visualization path.")
    parser.add_argument("--section-sec", type=float, default=24.0, help="Target highlight section length in seconds.")
    args = parser.parse_args()

    try:
        in_path = Path(strip_win_prefix(args.input)).resolve()
        if not in_path.exists():
            raise FileNotFoundError(f"Input media not found: {in_path}")

        sr = 22050
        samples = decode_mono_float32(in_path, sr=sr)
        duration_sec = round(float(len(samples) / sr), 3)

        onset, rms, low_energy, frame_rate = compute_features(samples, sr=sr)
        bpm = estimate_bpm(onset, frame_rate)
        beats, downbeats = track_beats(onset, low_energy, frame_rate, bpm)
        drop_sec, section_start = find_drop_and_section(
            rms, low_energy, onset, frame_rate, duration_sec, float(args.section_sec), beats
        )

        # Compact ~2Hz energy curve for downstream tools
        step = max(1, int(round(frame_rate / 2.0)))
        rms_max = float(np.max(rms)) + 1e-9
        energy_curve = [
            {"t": round(i / frame_rate, 2), "energy": round(float(rms[i] / rms_max), 4)}
            for i in range(0, len(rms), step)
        ]

        out_json = (
            Path(strip_win_prefix(args.out_json)).resolve()
            if args.out_json
            else in_path.with_name(f"{in_path.stem}_beats.json")
        )
        out_json.parent.mkdir(parents=True, exist_ok=True)
        beats_doc = {
            "source": str(in_path),
            "bpm": bpm,
            "beat_interval_sec": round(60.0 / bpm, 4) if bpm > 0 else 0.5,
            "duration_sec": duration_sec,
            "best_drop_sec": drop_sec,
            "best_section_start_sec": section_start,
            "section_sec": float(args.section_sec),
            "beat_count": len(beats),
            "beats": beats,
            "downbeats": downbeats,
            "energy_curve": energy_curve,
        }
        out_json.write_text(json.dumps(beats_doc, indent=2), encoding="utf-8")

        energy_png_path: str | None = None
        if args.out_png:
            out_png = Path(strip_win_prefix(args.out_png)).resolve()
            energy_png_path = render_energy_png(
                out_png,
                rms,
                frame_rate,
                duration_sec,
                bpm,
                beats,
                downbeats,
                drop_sec,
                section_start,
                float(args.section_sec),
            )

        sys.stdout.write(
            json.dumps(
                {
                    "ok": True,
                    "bpm": bpm,
                    "duration_sec": duration_sec,
                    "best_drop_sec": drop_sec,
                    "best_section_start_sec": section_start,
                    "beat_count": len(beats),
                    "beats_json": str(out_json),
                    "energy_png": energy_png_path,
                }
            )
            + "\n"
        )
    except Exception as exc:
        sys.stdout.write(
            json.dumps(
                {
                    "ok": False,
                    "bpm": 0,
                    "duration_sec": 0,
                    "best_drop_sec": 0,
                    "best_section_start_sec": 0,
                    "beat_count": 0,
                    "beats_json": None,
                    "energy_png": None,
                    "error": str(exc),
                }
            )
            + "\n"
        )
        sys.exit(1)


if __name__ == "__main__":
    main()
