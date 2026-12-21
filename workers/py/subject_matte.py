#!/usr/bin/env python3
"""
Cutroom Local CPU Subject Matte / Background Cutout Worker (subject_matte.py).

Supports:
  - `--mode image`: Outputs RGBA transparent PNG.
    Cascade: rembg -> mediapipe -> cv2 GrabCut -> graceful JSON error with pip hint.
  - `--mode video`: Outputs RGBA `.mov` (qtrle) or alpha-matte `.mp4`.
    Cascade: rembg -> mediapipe -> graceful JSON error with pip hint.

Never crashes with raw tracebacks when optional matting packages are missing.
Prints a single valid JSON object to stdout; diagnostics go to stderr.
"""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

INSTALL_HINT = "pip install \"rembg[cpu]\"  (or rerun Cutroom setup: it is in workers/py/requirements.txt)"
# Fast, clean human matte (~0.2 s/frame on CPU). `birefnet-portrait` is finer on hair but ~40x slower.
DEFAULT_MODEL = "u2net_human_seg"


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


def log(msg: str) -> None:
    print(f"[subject_matte] {msg}", file=sys.stderr)


_IMAGE_MODEL = [DEFAULT_MODEL]


def matte_image_rembg(in_path: Path, out_path: Path) -> bool:
    try:
        from rembg import new_session, remove  # type: ignore
    except Exception:
        return False

    raw = in_path.read_bytes()
    result = remove(raw, session=new_session(_IMAGE_MODEL[0]))
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(result)
    return out_path.exists() and out_path.stat().st_size > 100


def matte_image_mediapipe(in_path: Path, out_path: Path) -> bool:
    try:
        import mediapipe as mp  # type: ignore
        import numpy as np
        from PIL import Image  # type: ignore
    except Exception:
        return False

    try:
        img = Image.open(in_path).convert("RGB")
        rgb = np.array(img)
        with mp.solutions.selfie_segmentation.SelfieSegmentation(model_selection=1) as seg:
            res = seg.process(rgb)
            if res.segmentation_mask is None:
                return False
            mask = np.clip((res.segmentation_mask - 0.15) / 0.7, 0.0, 1.0)
            alpha = (mask * 255.0).astype(np.uint8)
        rgba = np.dstack([rgb, alpha])
        out_path.parent.mkdir(parents=True, exist_ok=True)
        Image.fromarray(rgba, mode="RGBA").save(str(out_path), format="PNG")
        return True
    except Exception as exc:
        log(f"mediapipe image matte failed: {exc}")
        return False


def matte_image_cv2_grabcut(in_path: Path, out_path: Path) -> bool:
    try:
        import cv2  # type: ignore
        import numpy as np
    except Exception:
        return False

    try:
        bgr = cv2.imread(str(in_path), cv2.IMREAD_COLOR)
        if bgr is None:
            return False
        h, w = bgr.shape[:2]
        mask = np.zeros((h, w), np.uint8)
        bgd_model = np.zeros((1, 65), np.float64)
        fgd_model = np.zeros((1, 65), np.float64)
        margin_x = max(1, int(w * 0.08))
        margin_y = max(1, int(h * 0.06))
        rect = (margin_x, margin_y, max(2, w - 2 * margin_x), max(2, h - 2 * margin_y))
        cv2.grabCut(bgr, mask, rect, bgd_model, fgd_model, 5, cv2.GC_INIT_WITH_RECT)
        fg = np.where((mask == 2) | (mask == 0), 0, 255).astype(np.uint8)
        # Soften edges slightly
        fg = cv2.GaussianBlur(fg, (5, 5), 0)
        bgra = cv2.cvtColor(bgr, cv2.COLOR_BGR2BGRA)
        bgra[:, :, 3] = fg
        out_path.parent.mkdir(parents=True, exist_ok=True)
        return bool(cv2.imwrite(str(out_path), bgra))
    except Exception as exc:
        log(f"cv2 GrabCut failed: {exc}")
        return False


def matte_video_frames(
    in_path: Path,
    out_path: Path,
    fps: int,
    max_sec: float,
    start_sec: float = 0.0,
    model: str = DEFAULT_MODEL,
    smooth: float = 0.35,
) -> tuple[bool, str, int]:
    engine = ""
    rembg_remove = None
    rembg_session = None
    mp_mod = None

    try:
        from rembg import new_session, remove  # type: ignore

        rembg_remove = remove
        rembg_session = new_session(model or DEFAULT_MODEL)
        engine = f"rembg:{model or DEFAULT_MODEL}"
    except Exception:
        try:
            import mediapipe as mp  # type: ignore
            from PIL import Image  # noqa: F401  # type: ignore

            mp_mod = mp
            engine = "mediapipe"
        except Exception:
            return False, "", 0

    ffmpeg = find_bin("ffmpeg")
    with tempfile.TemporaryDirectory(prefix="cutroom_matte_") as tmp:
        tmp_dir = Path(tmp)
        in_dir = tmp_dir / "in_frames"
        out_dir = tmp_dir / "out_frames"
        in_dir.mkdir()
        out_dir.mkdir()

        extract_cmd = [
            ffmpeg,
            "-y",
            "-v",
            "error",
            "-ss",
            f"{max(0.0, start_sec):.3f}",
            "-i",
            str(in_path),
            "-t",
            f"{max(0.2, max_sec):.3f}",
            "-vf",
            f"fps={max(1, min(60, fps))}",
            str(in_dir / "f_%05d.png"),
        ]
        proc = subprocess.run(extract_cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        if proc.returncode != 0:
            err = proc.stderr.decode("utf-8", errors="ignore").strip()
            raise RuntimeError(f"ffmpeg frame extraction failed: {err[-300:]}")

        frames = sorted(in_dir.glob("f_*.png"))
        if not frames:
            raise RuntimeError("No video frames extracted from input.")

        if engine.startswith("rembg") and rembg_remove is not None:
            import numpy as np
            from PIL import Image  # type: ignore

            prev = None
            k = max(0.0, min(0.8, smooth))
            for f in frames:
                rgb_img = Image.open(f).convert("RGB")
                mask_img = rembg_remove(rgb_img, session=rembg_session, only_mask=True)
                alpha = np.asarray(mask_img.convert("L"), dtype=np.float32)
                # Temporal smoothing kills per-frame edge shimmer without lagging real motion much
                if prev is not None and k > 0:
                    alpha = alpha * (1.0 - k) + prev * k
                prev = alpha
                rgba = np.dstack([np.asarray(rgb_img), np.clip(alpha, 0, 255).astype(np.uint8)])
                Image.fromarray(rgba, mode="RGBA").save(str(out_dir / f.name), format="PNG")
        elif engine == "mediapipe" and mp_mod is not None:
            import numpy as np
            from PIL import Image  # type: ignore

            with mp_mod.solutions.selfie_segmentation.SelfieSegmentation(model_selection=1) as seg:
                for f in frames:
                    rgb = np.array(Image.open(f).convert("RGB"))
                    res = seg.process(rgb)
                    if res.segmentation_mask is not None:
                        mask = np.clip((res.segmentation_mask - 0.15) / 0.7, 0.0, 1.0)
                        alpha = (mask * 255.0).astype(np.uint8)
                    else:
                        alpha = np.full(rgb.shape[:2], 255, dtype=np.uint8)
                    rgba = np.dstack([rgb, alpha])
                    Image.fromarray(rgba, mode="RGBA").save(str(out_dir / f.name), format="PNG")

        out_path.parent.mkdir(parents=True, exist_ok=True)
        suffix = out_path.suffix.lower()
        if suffix == ".mp4":
            # Export grayscale alpha matte video for MP4 pipelines
            enc_cmd = [
                ffmpeg,
                "-y",
                "-v",
                "error",
                "-framerate",
                str(fps),
                "-i",
                str(out_dir / "f_%05d.png"),
                "-vf",
                "alphaextract,format=yuv420p",
                "-c:v",
                "libx264",
                "-preset",
                "fast",
                "-crf",
                "16",
                str(out_path),
            ]
        else:
            # Lossless RGBA MOV via QuickTime RLE (qtrle) for crisp alpha compositing
            enc_cmd = [
                ffmpeg,
                "-y",
                "-v",
                "error",
                "-framerate",
                str(fps),
                "-i",
                str(out_dir / "f_%05d.png"),
                "-c:v",
                "qtrle",
                "-pix_fmt",
                "argb",
                str(out_path),
            ]
        proc2 = subprocess.run(enc_cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        if proc2.returncode != 0:
            err = proc2.stderr.decode("utf-8", errors="ignore").strip()
            raise RuntimeError(f"ffmpeg alpha encode failed: {err[-300:]}")

        return True, engine, len(frames)


def main() -> None:
    parser = argparse.ArgumentParser(description="Cutroom local CPU subject matte worker.")
    parser.add_argument("--input", required=True, help="Input image or video path.")
    parser.add_argument("--out", required=True, help="Output RGBA PNG (image) or MOV/MP4 (video).")
    parser.add_argument("--mode", choices=["image", "video"], default="image", help="Processing mode.")
    parser.add_argument("--fps", type=int, default=30, help="Frame rate for video matting (default: 30).")
    parser.add_argument("--max-sec", type=float, default=10.0, help="Max duration in seconds for video mode.")
    parser.add_argument("--start", type=float, default=0.0, help="Start offset in seconds for video mode.")
    parser.add_argument("--model", default=DEFAULT_MODEL, help="rembg model (u2net_human_seg | birefnet-portrait | isnet-general-use).")
    parser.add_argument("--smooth", type=float, default=0.35, help="Temporal alpha smoothing 0..0.8 (video mode).")
    args = parser.parse_args()

    try:
        in_path = Path(strip_win_prefix(args.input)).resolve()
        out_path = Path(strip_win_prefix(args.out)).resolve()
        if not in_path.exists():
            raise FileNotFoundError(f"Input file not found: {in_path}")

        if args.mode == "image":
            _IMAGE_MODEL[0] = str(args.model or DEFAULT_MODEL)
            engine = ""
            if matte_image_rembg(in_path, out_path):
                engine = "rembg"
            elif matte_image_mediapipe(in_path, out_path):
                engine = "mediapipe"
            elif matte_image_cv2_grabcut(in_path, out_path):
                engine = "cv2_grabcut"

            if not engine:
                sys.stdout.write(
                    json.dumps(
                        {
                            "ok": False,
                            "mode": "image",
                            "needs_install": INSTALL_HINT,
                            "message": (
                                "No local image matting library installed (tried rembg, mediapipe, cv2). "
                                f"Install with: {INSTALL_HINT}"
                            ),
                        }
                    )
                    + "\n"
                )
                return

            sys.stdout.write(
                json.dumps(
                    {
                        "ok": True,
                        "mode": "image",
                        "engine": engine,
                        "out_path": str(out_path),
                    }
                )
                + "\n"
            )
            return

        # Video mode
        ok, engine, frame_count = matte_video_frames(
            in_path,
            out_path,
            int(args.fps),
            float(args.max_sec),
            float(args.start),
            str(args.model),
            float(args.smooth),
        )
        if not ok:
            sys.stdout.write(
                json.dumps(
                    {
                        "ok": False,
                        "mode": "video",
                        "needs_install": INSTALL_HINT,
                        "message": (
                            "No local video matting library installed (tried rembg, mediapipe). "
                            f"Install with: {INSTALL_HINT}"
                        ),
                    }
                )
                + "\n"
            )
            return

        sys.stdout.write(
            json.dumps(
                {
                    "ok": True,
                    "mode": "video",
                    "engine": engine,
                    "out_path": str(out_path),
                    "frame_count": frame_count,
                    "fps": int(args.fps),
                }
            )
            + "\n"
        )
    except Exception as exc:
        sys.stdout.write(
            json.dumps(
                {
                    "ok": False,
                    "mode": args.mode,
                    "message": str(exc),
                }
            )
            + "\n"
        )
        sys.exit(1)


if __name__ == "__main__":
    main()
