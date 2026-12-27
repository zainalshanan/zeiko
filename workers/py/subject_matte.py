#!/usr/bin/env python3
"""
Zeiko Local Subject Matte / Background Cutout Worker (subject_matte.py).

Supports:
  - `--mode image`: Outputs RGBA transparent PNG.
    Cascade: rembg -> mediapipe -> cv2 GrabCut -> graceful JSON error with pip hint.
  - `--mode video`: Outputs RGBA `.mov` (png) or alpha-matte `.mp4`.
    Streams raw frames directly between ffmpeg decode/encode pipes (zero temp PNGs)
    and auto-selects GPU ONNX Runtime providers (CUDA / DirectML / CoreML) when available.

Never crashes with raw tracebacks when optional matting packages are missing.
Prints a single valid JSON object to stdout; diagnostics go to stderr.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

INSTALL_HINT = "Rerun Zeiko setup: rembg is in workers/py/requirements.txt"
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


def select_onnx_providers() -> list[str]:
    """Prefer GPU ONNX Runtime providers (CUDA / DirectML / CoreML) when available, with CPU fallback."""
    if os.environ.get("ZEIKO_NO_GPU"):
        return ["CPUExecutionProvider"]
    try:
        import onnxruntime as ort  # type: ignore

        avail = set(ort.get_available_providers())
    except Exception:
        return ["CPUExecutionProvider"]

    preferred = [
        "CUDAExecutionProvider",
        "DmlExecutionProvider",
        "CoreMLExecutionProvider",
        "CPUExecutionProvider",
    ]
    chosen = [p for p in preferred if p in avail]
    return chosen or ["CPUExecutionProvider"]


def create_rembg_session(model: str):
    from rembg import new_session  # type: ignore

    providers = select_onnx_providers()
    try:
        return new_session(model, providers=providers), providers[0]
    except TypeError:
        return new_session(model), "CPUExecutionProvider"


class U2Net:
    """The same steps rembg takes for a u2net mask, without its slow full-size resizes."""

    def __init__(self, session):
        self.session = session
        self.input, self.output = session.get_inputs()[0].name, session.get_outputs()[0].name

    def __call__(self, rgb):
        import numpy as np
        from PIL import Image  # type: ignore

        h, w = rgb.shape[:2]
        small = np.asarray(Image.fromarray(rgb).resize((320, 320), Image.Resampling.BOX), dtype=np.float32)
        small = small / max(float(small.max()), 1e-6)
        small = (small - np.float32([0.485, 0.456, 0.406])) / np.float32([0.229, 0.224, 0.225])
        m = self.session.run([self.output], {self.input: small.transpose(2, 0, 1)[None]})[0][0, 0]
        m = (m - m.min()) / max(float(m.max() - m.min()), 1e-6) * 255.0
        # As 8 bits, like rembg: enlarging the full-precision mask is several times slower.
        big = Image.fromarray(m.astype(np.uint8)).resize((w, h), Image.Resampling.BICUBIC)
        return np.asarray(big, dtype=np.float32)

    @staticmethod
    def near(alpha):
        """Non-zero within about 8 px (worked out at a quarter scale) of anything visible."""
        import numpy as np
        from PIL import Image, ImageFilter  # type: ignore

        h, w = alpha.shape
        seen = Image.fromarray((alpha > 0).astype(np.uint8) * 255).resize((max(1, w // 4), max(1, h // 4)), Image.Resampling.BOX)
        seen = seen.point(lambda v: 255 if v else 0).filter(ImageFilter.MaxFilter(5))
        return np.asarray(seen.resize((w, h), Image.Resampling.NEAREST))


def probe_video_dims(in_path: Path) -> tuple[int, int]:
    """Return effective (width, height) after ffmpeg auto-rotation."""
    ffprobe = find_bin("ffprobe")
    cmd = [
        ffprobe,
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=width,height:stream_tags=rotate:stream_side_data=rotation",
        "-of",
        "json",
        str(in_path),
    ]
    proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if proc.returncode != 0:
        raise RuntimeError(f"ffprobe failed: {proc.stderr.decode('utf-8', errors='ignore')[-200:]}")
    info = json.loads(proc.stdout.decode("utf-8", errors="ignore") or "{}")
    streams = info.get("streams") or []
    if not streams:
        raise RuntimeError("No video stream found in input.")
    st = streams[0]
    w = int(st["width"])
    h = int(st["height"])
    rot = 0
    tags = st.get("tags") or {}
    if "rotate" in tags:
        try:
            rot = int(float(tags["rotate"]))
        except Exception:
            rot = 0
    for sd in st.get("side_data_list") or []:
        if "rotation" in sd:
            try:
                rot = int(float(sd["rotation"]))
            except Exception:
                pass
    if abs(rot) % 180 == 90:
        w, h = h, w
    return w, h


def matte_image_rembg(in_path: Path, out_path: Path) -> bool:
    try:
        from rembg import remove  # type: ignore
    except Exception:
        return False

    raw = in_path.read_bytes()
    session, _ = create_rembg_session(_IMAGE_MODEL[0])
    result = remove(raw, session=session)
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
) -> tuple[bool, str, int, str]:
    engine = ""
    provider = "CPUExecutionProvider"
    rembg_remove = None
    rembg_session = None
    mp_mod = None
    u2net = None

    try:
        from rembg import remove  # type: ignore

        rembg_remove = remove
        rembg_session, provider = create_rembg_session(model or DEFAULT_MODEL)
        engine = f"rembg:{model or DEFAULT_MODEL}"
        u2net = U2Net(rembg_session.inner_session) if (model or DEFAULT_MODEL).startswith("u2net") else None
    except Exception:
        try:
            import mediapipe as mp  # type: ignore
            from PIL import Image  # noqa: F401  # type: ignore

            mp_mod = mp
            engine = "mediapipe"
        except Exception:
            return False, "", 0, ""

    import numpy as np
    from PIL import Image  # type: ignore

    ffmpeg = find_bin("ffmpeg")
    w, h = probe_video_dims(in_path)
    safe_fps = max(1, min(60, fps))
    frame_bytes = w * h * 3

    out_path.parent.mkdir(parents=True, exist_ok=True)
    suffix = out_path.suffix.lower()
    is_mp4 = suffix == ".mp4"

    dec_cmd = [
        ffmpeg,
        "-v",
        "error",
        "-ss",
        f"{max(0.0, start_sec):.3f}",
        "-i",
        str(in_path),
        "-t",
        f"{max(0.2, max_sec):.3f}",
        "-vf",
        f"fps={safe_fps}",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "pipe:1",
    ]
    if is_mp4:
        enc_cmd = [
            ffmpeg,
            "-y",
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "gray",
            "-s",
            f"{w}x{h}",
            "-r",
            str(safe_fps),
            "-i",
            "pipe:0",
            "-vf",
            "format=yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-crf",
            "16",
            str(out_path),
        ]
    else:
        enc_cmd = [
            ffmpeg,
            "-y",
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            f"{w}x{h}",
            "-r",
            str(safe_fps),
            "-i",
            "pipe:0",
            "-c:v",
            # Lossless like qtrle, about 5x faster to write and half the size.
            "png",
            "-compression_level",
            "1",
            "-pred",
            "sub",
            "-pix_fmt",
            "rgba",
            str(out_path),
        ]

    dec = subprocess.Popen(dec_cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    enc = subprocess.Popen(enc_cmd, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    assert dec.stdout is not None and enc.stdin is not None

    frame_count = 0
    prev = None
    k = max(0.0, min(0.8, smooth))

    try:
        if engine.startswith("rembg") and rembg_remove is not None:
            while True:
                raw = dec.stdout.read(frame_bytes)
                if len(raw) < frame_bytes:
                    break
                rgb = np.frombuffer(raw, dtype=np.uint8).reshape((h, w, 3))
                if u2net:
                    alpha = u2net(rgb)
                else:
                    mask_img = rembg_remove(Image.fromarray(rgb, mode="RGB"), session=rembg_session, only_mask=True)
                    alpha = np.asarray(mask_img.convert("L"), dtype=np.float32)
                if prev is not None and k > 0:
                    alpha = alpha * (1.0 - k) + prev * k
                prev = alpha
                alpha_u8 = np.clip(alpha, 0, 255).astype(np.uint8)
                if is_mp4:
                    enc.stdin.write(alpha_u8.tobytes())
                else:
                    rgba = np.empty((h, w, 4), dtype=np.uint8)
                    rgba[:, :, :3] = rgb
                    rgba[:, :, 3] = alpha_u8
                    # Blank the picture nobody sees: files get far smaller. A margin stays, so scaling
                    # the cut-out later can't pull black into its edge.
                    if u2net:
                        rgba[u2net.near(alpha_u8) == 0, :3] = 0
                    enc.stdin.write(rgba.tobytes())
                frame_count += 1
        elif engine == "mediapipe" and mp_mod is not None:
            with mp_mod.solutions.selfie_segmentation.SelfieSegmentation(model_selection=1) as seg:
                while True:
                    raw = dec.stdout.read(frame_bytes)
                    if len(raw) < frame_bytes:
                        break
                    rgb = np.frombuffer(raw, dtype=np.uint8).reshape((h, w, 3))
                    res = seg.process(rgb)
                    if res.segmentation_mask is not None:
                        mask = np.clip((res.segmentation_mask - 0.15) / 0.7, 0.0, 1.0)
                        alpha_u8 = (mask * 255.0).astype(np.uint8)
                    else:
                        alpha_u8 = np.full((h, w), 255, dtype=np.uint8)
                    if is_mp4:
                        enc.stdin.write(alpha_u8.tobytes())
                    else:
                        rgba = np.empty((h, w, 4), dtype=np.uint8)
                        rgba[:, :, :3] = rgb
                        rgba[:, :, 3] = alpha_u8
                        enc.stdin.write(rgba.tobytes())
                    frame_count += 1
    finally:
        try:
            enc.stdin.close()
        except Exception:
            pass
        try:
            dec.stdout.close()
        except Exception:
            pass

    dec_err = dec.stderr.read().decode("utf-8", errors="ignore").strip() if dec.stderr else ""
    enc_err = enc.stderr.read().decode("utf-8", errors="ignore").strip() if enc.stderr else ""
    dec_rc = dec.wait()
    enc_rc = enc.wait()

    if dec_rc != 0:
        raise RuntimeError(f"ffmpeg frame decode failed: {dec_err[-300:]}")
    if frame_count == 0:
        raise RuntimeError("No video frames extracted from input.")
    if enc_rc != 0:
        raise RuntimeError(f"ffmpeg alpha encode failed: {enc_err[-300:]}")

    return True, engine, frame_count, provider


def main() -> None:
    parser = argparse.ArgumentParser(description="Zeiko local CPU subject matte worker.")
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
        ok, engine, frame_count, provider = matte_video_frames(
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
                    "provider": provider,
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
