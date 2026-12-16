#!/usr/bin/env python3
"""
Cutroom Local Procedural Foley & SFX Synthesizer (sfx_synth.py).

Inspired by `earshot` (922 CPU-only sounds for coding agents):
  1. If `earshot` CLI is installed (`pip install "earshot @ git+https://github.com/Leonxlnx/earshot"`),
     delegates free-text prompts directly to `earshot make` (unlocking 922 realistic foley & ambience sounds).
  2. Otherwise, synthesizes crisp cinema-grade local WAV assets via FFmpeg audio synthesis — zero API keys,
     zero internet, clean loudness headroom:
     `drone-dark`, `drone-warm`, `riser-tension`, `sub-drop`, `micro-click`,
     `paper-rustle`, `soft-whoosh`, `data-blip`, `shutter`, `typewriter`.
"""

from __future__ import annotations

import argparse
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

from qa_guardrails import find_bin, strip_win_prefix


def slugify(text: str) -> str:
    return re.sub(r"[^a-z0-9]+", "_", text.lower()).strip("_")[:42] or "sfx"


PRESET_GRAPHS = {
    "drone-dark": lambda d: f"aevalsrc='0.14*sin(2*PI*55*t)+0.09*sin(2*PI*82.4*t)+0.05*sin(2*PI*110.2*t+sin(0.6*t))':s=48000:d={d:.2f},lowpass=f=240,afade=t=in:st=0:d=1.2,afade=t=out:st={max(0.2, d - 1.2):.2f}:d=1.2,volume=-18dB",
    "drone-warm": lambda d: f"aevalsrc='0.13*sin(2*PI*130.8*t)+0.08*sin(2*PI*196*t)+0.06*sin(2*PI*261.6*t+0.5*sin(0.4*t))':s=48000:d={d:.2f},lowpass=f=420,afade=t=in:st=0:d=1.0,afade=t=out:st={max(0.2, d - 1.0):.2f}:d=1.0,volume=-19dB",
    "riser-tension": lambda d: f"anoisesrc=c=pink:r=48000:d={d:.2f},highpass=f=180,lowpass=f=2400,afade=t=in:st=0:d={d * 0.92:.2f}:curve=exp,afade=t=out:st={d * 0.92:.2f}:d={max(0.05, d * 0.08):.2f},volume=-10dB",
    "sub-drop": lambda d: f"aevalsrc='0.55*sin(2*PI*(110*exp(-2.8*t)+34)*t)*exp(-2.2*t)':s=48000:d={d:.2f},lowpass=f=180,afade=t=in:st=0:d=0.01,volume=-6dB",
    "micro-click": lambda d: f"aevalsrc='0.45*sin(2*PI*1850*t)*exp(-95*t)+0.25*sin(2*PI*420*t)*exp(-65*t)':s=48000:d={min(d, 0.14):.2f},volume=-8dB",
    "paper-rustle": lambda d: f"anoisesrc=c=white:r=48000:d={min(d, 0.45):.2f},bandpass=f=2800:w=2200,afade=t=in:st=0:d=0.04,afade=t=out:st=0.09:d={max(0.08, min(d, 0.45) - 0.09):.2f},volume=-14dB",
    "soft-whoosh": lambda d: f"anoisesrc=c=pink:r=48000:d={min(d, 0.55):.2f},bandpass=f=520:w=420,afade=t=in:st=0:d=0.14:curve=qsin,afade=t=out:st=0.18:d={max(0.1, min(d, 0.55) - 0.18):.2f},volume=-11dB",
    "data-blip": lambda d: f"aevalsrc='0.35*sin(2*PI*1320*t)*exp(-24*t)+0.2*sin(2*PI*1980*t)*exp(-32*t)':s=48000:d={min(d, 0.22):.2f},volume=-10dB",
    "shutter": lambda d: f"anoisesrc=c=white:r=48000:d={min(d, 0.16):.2f},bandpass=f=3200:w=1800,afade=t=in:st=0:d=0.005,afade=t=out:st=0.025:d=0.09,volume=-10dB",
    "typewriter": lambda d: f"anoisesrc=c=white:r=48000:d={min(d, 0.09):.2f},bandpass=f=4200:w=2400,afade=t=in:st=0:d=0.003,afade=t=out:st=0.015:d=0.06,volume=-11dB",
}


def pick_preset(prompt: str) -> str:
    low = prompt.lower()
    if low in PRESET_GRAPHS:
        return low
    if any(k in low for k in ("drone", "ambient", "pad", "room tone", "atmosphere")):
        return "drone-warm" if any(k in low for k in ("warm", "soft", "calm", "hope")) else "drone-dark"
    if any(k in low for k in ("riser", "build", "swell", "tension")):
        return "riser-tension"
    if any(k in low for k in ("drop", "boom", "impact", "sub", "thud", "bass")):
        return "sub-drop"
    if any(k in low for k in ("paper", "page", "card", "slide", "rustle")):
        return "paper-rustle"
    if any(k in low for k in ("whoosh", "swoosh", "whip", "wind", "air", "pan")):
        return "soft-whoosh"
    if any(k in low for k in ("blip", "ping", "node", "data", "signal", "notification")):
        return "data-blip"
    if any(k in low for k in ("shutter", "camera", "snap", "photo")):
        return "shutter"
    if any(k in low for k in ("type", "key", "keyboard")):
        return "typewriter"
    return "micro-click"


def main() -> None:
    parser = argparse.ArgumentParser(description="Synthesize local SFX/foley/drones (earshot or built-in FFmpeg synth).")
    parser.add_argument("--out-dir", required=True)
    parser.add_argument("--prompt", required=True, help="Preset name or natural-language description (e.g. 'soft paper rustle').")
    parser.add_argument("--name", default="")
    parser.add_argument("--duration-sec", type=float, default=0.0)
    args = parser.parse_args()

    try:
        out_dir = Path(strip_win_prefix(args.out_dir)).resolve()
        out_dir.mkdir(parents=True, exist_ok=True)
        fname = slugify(args.name or args.prompt) + ".wav"
        out_path = out_dir / fname

        # 1. Prefer `earshot` if user has it installed locally (922 procedural/learned foley sounds!)
        earshot_bin = shutil.which("earshot")
        if earshot_bin and args.prompt.lower() not in PRESET_GRAPHS:
            proc = subprocess.run(
                [earshot_bin, "make", args.prompt, "-o", str(out_path)],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            if proc.returncode == 0 and out_path.exists() and out_path.stat().st_size > 256:
                sys.stdout.write(
                    json.dumps(
                        {
                            "ok": True,
                            "engine": "earshot",
                            "prompt": args.prompt,
                            "file": f"assets/sfx/{fname}",
                            "absolute_path": str(out_path),
                            "bytes": out_path.stat().st_size,
                            "log": proc.stdout.decode("utf-8", errors="ignore").strip()[:300],
                        }
                    )
                    + "\n"
                )
                return

        # 2. Built-in zero-dependency procedural synthesis via FFmpeg
        preset = pick_preset(args.prompt)
        default_dur = 8.0 if preset.startswith("drone") else (2.0 if preset == "riser-tension" else (0.9 if preset == "sub-drop" else 0.45))
        dur = max(0.08, min(30.0, args.duration_sec if args.duration_sec > 0 else default_dur))
        graph = PRESET_GRAPHS[preset](dur)

        ffmpeg = find_bin("ffmpeg")
        proc = subprocess.run(
            [
                ffmpeg,
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                graph,
                "-ac",
                "2",
                "-ar",
                "48000",
                "-c:a",
                "pcm_s16le",
                str(out_path),
            ],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        if proc.returncode != 0 or not out_path.exists():
            raise RuntimeError(proc.stderr.decode("utf-8", errors="ignore").strip() or "FFmpeg SFX synth failed")

        sys.stdout.write(
            json.dumps(
                {
                    "ok": True,
                    "engine": "cutroom-synth",
                    "preset": preset,
                    "prompt": args.prompt,
                    "duration_sec": round(dur, 2),
                    "file": f"assets/sfx/{fname}",
                    "absolute_path": str(out_path),
                    "bytes": out_path.stat().st_size,
                    "earshot_available": bool(earshot_bin),
                }
            )
            + "\n"
        )
    except Exception as exc:
        sys.stdout.write(json.dumps({"ok": False, "error": str(exc)}) + "\n")
        sys.exit(1)


if __name__ == "__main__":
    main()
