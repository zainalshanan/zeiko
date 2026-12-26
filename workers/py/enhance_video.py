#!/usr/bin/env python3
"""
Zeiko local enhancement worker (enhance_video.py).

Heavier jobs that run on the user's own computer instead of a paid service:
  upscale      sharper, larger picture (Real-ESRGAN, graphics card)
  smooth       higher frame rate, or real slow motion (RIFE, graphics card)
  stabilize    steadies handheld footage (vid.stab, processor)
  denoise      removes grain from dark footage (processor)
  clean_audio  removes hiss, fans and room noise from a voice (DeepFilterNet, processor)
  check        what this computer can do

The programs are downloaded once, checksum-verified, into `.runtime/tools`. Before a long job it times
a few frames, and stops with an estimate if the job would take longer than `--max-minutes`.
The original file is never changed. Prints one JSON object to stdout; diagnostics go to stderr.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from model_files import fetch
from shot_sheets import find_bin, strip_win_prefix

TOOLS = Path(__file__).resolve().parents[2] / ".runtime" / "tools"
ESRGAN = "https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesrgan-ncnn-vulkan-20220424-{}.zip"
RIFE = "https://github.com/nihui/rife-ncnn-vulkan/releases/download/20221029/rife-ncnn-vulkan-20221029-{}.zip"
GENERAL = "https://raw.githubusercontent.com/upscayl/custom-models/4b6d2cfa59c7442af115dfc6e50fd8d7d40b96ef/models/{}"
DEEP = "https://github.com/Rikorose/DeepFilterNet/releases/download/v0.5.6/deep-filter-0.5.6-{}"
RIFE_MODEL = "rife-v4.6"
SHA = {
    "RealESRGAN_General_WDN_x4_v3.bin": "74eae91a6230cbe5b931be6c49141faaff0034976933d4da9accb77c329c8a78",
    "RealESRGAN_General_WDN_x4_v3.param": "22174924330297357434ad21ed0af7f4b820008d2a502b492754d130d4142714",
    "realesrgan-ncnn-vulkan-20220424-macos.zip": "e0ad05580abfeb25f8d8fb55aaf7bedf552c375b5b4d9bd3c8d59764d2cc333a",
    "realesrgan-ncnn-vulkan-20220424-ubuntu.zip": "e5aa6eb131234b87c0c51f82b89390f5e3e642b7b70f2b9bbe95b6a285a40c96",
    "realesrgan-ncnn-vulkan-20220424-windows.zip": "abc02804e17982a3be33675e4d471e91ea374e65b70167abc09e31acb412802d",
    "deep-filter-0.5.6-aarch64-apple-darwin": "4601e7f4e4c03e59a4c5b5000216ef3add3e808799cfccd95e14e83ea4611081",
    "deep-filter-0.5.6-aarch64-unknown-linux-gnu": "14e02a1c0028f3ca0bdf83b62b3336e56ba0556894ef295a95e8573f06557166",
    "deep-filter-0.5.6-x86_64-apple-darwin": "d3be84003acb7c23e738ad7f70a158ec779a8d233a82e7fa3e717d112eb5b50f",
    "deep-filter-0.5.6-x86_64-pc-windows-msvc.exe": "75e11fa16445f560cb6b021521ddb89e89270d13b83089705d98776f58fd7915",
    "deep-filter-0.5.6-x86_64-unknown-linux-musl": "70775e251eee44c0f2451a1e833326cf8bcbbe304d3e7cd12851e6fce72ef7da",
    "rife-ncnn-vulkan-20221029-macos.zip": "4a63a1f3c9c715773c57d2ee51df1b315ed20cd6c63103e45c483ecc4400b595",
    "rife-ncnn-vulkan-20221029-ubuntu.zip": "1e2c7ee7fa7daa326542d50622f0afedc80cf6f1858bda411d16385ffa5cdf68",
    "rife-ncnn-vulkan-20221029-windows.zip": "d8e4d772d26cd8006ef0ad0bc82eb191b53c68677d1ae2f42506d74cbbbea606",
}
CHUNK = 48  # frames handed to the graphics card at a time, which also bounds the disk space used
SHORT_EDGE = {"1080p": 1080, "1440p": 1440, "4k": 2160}


# ------------------------------------------------------------------ the computer


def quiet(cmd: list[str], **kw) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace", **kw)


def find_gpu() -> dict | None:
    """The best graphics card, or None. Memory is only known for some makes."""
    if shutil.which("nvidia-smi"):
        got = quiet(["nvidia-smi", "--query-gpu=name,memory.total", "--format=csv,noheader,nounits"])
        cards = [ln.rsplit(",", 1) for ln in got.stdout.splitlines() if "," in ln] if got.returncode == 0 else []
        if cards:
            name, mb = max(cards, key=lambda c: float(c[1]))
            return {"name": name.strip(), "memory_gb": round(float(mb) / 1024, 1), "integrated": False}
    names: list[str] = []
    if sys.platform == "win32":
        ps = "Get-CimInstance Win32_VideoController | ForEach-Object { $_.Name }"
        names = quiet(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", ps]).stdout.splitlines()
    elif sys.platform == "darwin":
        names = re.findall(r"Chipset Model: (.+)", quiet(["system_profiler", "SPDisplaysDataType"]).stdout)
    elif shutil.which("lspci"):
        names = [ln.split(": ", 1)[-1] for ln in quiet(["lspci"]).stdout.splitlines() if "VGA" in ln or "3D controller" in ln]
    names = [n.strip() for n in names if n.strip() and not re.search(r"basic|virtual|remote|parsec|vmware|virtio", n, re.I)]
    if not names:
        return None
    integrated = lambda n: bool(re.search(r"intel(?!.*\barc\b)|radeon(\(tm\))? graphics|vega \d+ graphics", n, re.I))  # noqa: E731
    best = sorted(names, key=integrated)[0]
    return {"name": best, "memory_gb": None, "integrated": integrated(best)}


def has_filter(name: str) -> bool:
    return re.search(rf"\b{name}\b", quiet([find_bin("ffmpeg"), "-hide_banner", "-filters"]).stdout) is not None


def check() -> dict:
    gpu = find_gpu()
    if not gpu:
        speed = "No graphics card found, so AI upscaling and smoothing aren't offered here."
    elif gpu["integrated"]:
        speed = "Built-in graphics: AI upscaling and smoothing work but are slow. Keep to short clips."
    else:
        speed = "AI upscaling and smoothing will run on the graphics card. Jobs give a time estimate before a long wait."
    return {
        "ok": True,
        "gpu": gpu,
        "advice": speed,
        "tasks": {
            "upscale": {"available": bool(gpu), "download_mb": 55},
            "smooth": {"available": bool(gpu), "download_mb": 430},
            "stabilize": {"available": True, "download_mb": 0},
            "denoise": {"available": True, "download_mb": 0},
            "clean_audio": {"available": True, "download_mb": 30},
        },
    }


# ------------------------------------------------------------------ downloads


def os_name() -> str:
    return {"win32": "windows", "darwin": "macos"}.get(sys.platform, "ubuntu")


def zipped_tool(name: str, url: str, exe: str, keep=lambda member: True) -> Path:
    """Folder holding a tool that ships as a zip."""
    home = TOOLS / name
    program = home / (exe + (".exe" if sys.platform == "win32" else ""))
    if program.is_file():
        return home
    if os_name() == "ubuntu" and platform.machine() not in ("x86_64", "AMD64"):
        raise RuntimeError("There is no build of this tool for ARM Linux.")
    asset = url.format(os_name())
    file = asset.rsplit("/", 1)[1]
    archive = fetch(asset, TOOLS / "downloads" / file, SHA[file], name)
    fresh = TOOLS / f"{name}.{os.getpid()}.new"
    shutil.rmtree(fresh, ignore_errors=True)
    fresh.mkdir(parents=True)
    with zipfile.ZipFile(archive) as z:
        members = [m for m in z.namelist() if not m.endswith("/")]
        # Some of these archives wrap everything in one folder.
        tops = {m.split("/", 1)[0] for m in members}
        strip = f"{next(iter(tops))}/" if len(tops) == 1 and all("/" in m for m in members) else ""
        for m in members:
            rel = Path(m[len(strip):])
            if rel.is_absolute() or ".." in rel.parts or not keep(rel.as_posix()):
                continue
            (fresh / rel).parent.mkdir(parents=True, exist_ok=True)
            (fresh / rel).write_bytes(z.read(m))
    made = fresh / program.name
    if not made.is_file():
        raise RuntimeError(f"{program.name} wasn't in the download")
    made.chmod(0o755)
    shutil.rmtree(home, ignore_errors=True)
    fresh.rename(home)
    archive.unlink(missing_ok=True)
    return home


def esrgan() -> Path:
    home = zipped_tool("realesrgan", ESRGAN, "realesrgan-ncnn-vulkan", lambda m: not m.endswith((".jpg", ".mp4")))
    for ext in ("bin", "param"):
        file = f"RealESRGAN_General_WDN_x4_v3.{ext}"
        fetch(GENERAL.format(file), home / "models" / file, SHA[file], "the upscaling model")
    return home


def rife() -> Path:
    return zipped_tool("rife", RIFE, "rife-ncnn-vulkan", lambda m: "/" not in m or m.startswith(RIFE_MODEL + "/"))


def deep_filter() -> Path:
    arm = platform.machine().lower() in ("arm64", "aarch64")
    build = {
        "win32": "x86_64-pc-windows-msvc.exe",
        "darwin": "aarch64-apple-darwin" if arm else "x86_64-apple-darwin",
    }.get(sys.platform, "aarch64-unknown-linux-gnu" if arm else "x86_64-unknown-linux-musl")
    url = DEEP.format(build)
    file = url.rsplit("/", 1)[1]
    path = fetch(url, TOOLS / file, SHA[file], "the voice clean-up tool")
    path.chmod(0o755)
    return path


# ------------------------------------------------------------------ video in and out


def probe(path: Path) -> dict:
    out = quiet([find_bin("ffprobe"), "-v", "error", "-show_streams", "-show_format", "-of", "json", str(path)])
    data = json.loads(out.stdout or "{}")
    streams = data.get("streams", [])
    v = next((s for s in streams if s.get("codec_type") == "video" and not s.get("disposition", {}).get("attached_pic")), None)
    info = {
        "duration": float(data.get("format", {}).get("duration") or 0),
        "audio": any(s.get("codec_type") == "audio" for s in streams),
        "video": v is not None,
    }
    if v:
        w, h = int(v["width"]), int(v["height"])
        if any(int(s.get("rotation", 0) or 0) % 180 for s in v.get("side_data_list", [])):
            w, h = h, w
        num, den = (int(x) for x in (v.get("avg_frame_rate") or "30/1").split("/"))
        if not num or not den:
            num, den = 30, 1
        info.update(w=w, h=h, rate=f"{num}/{den}", fps=num / den, matrix=v.get("color_space"),
                    hdr=v.get("color_transfer") in ("smpte2084", "arib-std-b67"))
    return info


def decode_cmd(src: Path, meta: dict, start: float = 0.0, frames: int | None = None) -> list[str]:
    # Untagged video is BT.709 when it is HD; FFmpeg would guess BT.601 and shift the colours.
    matrix = "" if meta["matrix"] not in (None, "unknown") or min(meta["w"], meta["h"]) < 700 else "in_color_matrix=bt709"
    vf = f"fps={meta['rate']}" + (f",scale={matrix}" if matrix else "") + ",format=rgb24"
    cmd = [find_bin("ffmpeg"), "-v", "error"]
    if start:
        cmd += ["-ss", f"{start:.3f}"]
    cmd += ["-i", str(src), "-an", "-vf", vf]
    if frames:
        cmd += ["-frames:v", str(frames)]
    return [*cmd, "-f", "rawvideo", "-"]


class Encoder:
    """Takes raw RGB frames on a pipe and writes H.264, with the sound of `audio_from`."""

    def __init__(self, out: Path, size: tuple[int, int], final: tuple[int, int], rate: str, audio_from: Path | None):
        vf = f"scale={final[0]}:{final[1]}:flags=lanczos:out_color_matrix=bt709:out_range=tv,format=yuv420p"
        cmd = [find_bin("ffmpeg"), "-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{size[0]}x{size[1]}", "-r", rate, "-i", "-"]
        if audio_from:
            cmd += ["-i", str(audio_from), "-map", "0:v", "-map", "1:a:0", "-c:a", "aac", "-b:a", "256k"]
        cmd += ["-vf", vf, "-c:v", "libx264", "-preset", "fast", "-crf", "16", "-colorspace", "bt709", "-color_primaries", "bt709",
                "-color_trc", "bt709", "-movflags", "+faststart", str(out)]
        self.log = tempfile.TemporaryFile()
        self.proc = subprocess.Popen(cmd, stdin=subprocess.PIPE, stderr=self.log)

    def write(self, data: bytes) -> None:
        try:
            self.proc.stdin.write(data)
        except (BrokenPipeError, OSError) as exc:
            raise RuntimeError(f"Writing the video failed: {self.error()}") from exc

    def error(self) -> str:
        self.proc.wait()
        self.log.seek(0)
        return self.log.read().decode("utf-8", "replace")[-300:]

    def close(self) -> None:
        self.proc.stdin.close()
        if self.proc.wait() != 0:
            raise RuntimeError(f"Writing the video failed: {self.error()}")


def frames_of(cmd: list[str], w: int, h: int):
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE)
    size = w * h * 3
    try:
        while True:
            buf = proc.stdout.read(size)
            if len(buf) < size:
                return
            yield buf
    finally:
        proc.stdout.close()
        proc.kill()
        proc.wait()


def run_model(cmd: list[str], out_dir: Path, expect: int) -> list[Path]:
    got = quiet(cmd, cwd=str(Path(cmd[0]).parent))
    made = sorted(out_dir.iterdir())
    if got.returncode != 0 or len(made) < expect:
        tail = " ".join(ln for ln in got.stderr.splitlines() if "%" not in ln)[-300:]
        raise RuntimeError(f"The graphics card couldn't finish this ({tail or 'no reason given'}). Updating its driver often fixes it.")
    return made


class Batch:
    """A folder of frames for the graphics card, and the frames it gives back."""

    def __init__(self, command, w: int, h: int, pool: ThreadPoolExecutor, final: tuple[int, int] | None = None):
        self.command, self.w, self.h, self.pool, self.final = command, w, h, pool, final

    def __call__(self, frames: list[bytes], expect: int, use: int | None = None):
        from PIL import Image

        with tempfile.TemporaryDirectory(prefix="zeiko_frames_") as tmp:
            src, dst = Path(tmp) / "in", Path(tmp) / "out"
            src.mkdir(), dst.mkdir()

            def save(item):
                i, data = item
                Image.frombytes("RGB", (self.w, self.h), data).save(src / f"{i:08d}.jpg", quality=98, subsampling=0)

            list(self.pool.map(save, enumerate(frames, 1)))
            made = run_model(self.command(src, dst, expect), dst, expect)

            def load(path):
                with Image.open(path) as im:
                    if self.final:
                        im.draft("RGB", self.final)  # halves an oversized picture while decoding it
                    rgb = im.convert("RGB")
                    return rgb.size, rgb.tobytes()

            wanted = made[: use or expect]
            for i in range(0, len(wanted), 8):  # a few at a time: one 4K frame is 25 MB
                yield from self.pool.map(load, wanted[i : i + 8])


def seconds_per_frame(batch: Batch, src: Path, meta: dict, make) -> float:
    """Time a few frames from the middle, leaving out the program's start-up."""
    frames = list(frames_of(decode_cmd(src, meta, meta["duration"] / 2, 6), meta["w"], meta["h"]))
    if len(frames) < 4:
        return 0.0
    times = []
    for part in (frames[:2], frames):
        t = time.time()
        for _ in batch(part, make(len(part))):
            pass
        times.append(time.time() - t)
    return max(0.0, (times[1] - times[0]) / (len(frames) - 2))


class Progress:
    def __init__(self, project: str | None, label: str, total: int):
        self.path = Path(strip_win_prefix(project)) / ".vh-progress.json" if project else None
        self.label, self.total, self.last = label, total, 0.0

    def at(self, done: int) -> None:
        if not self.path or time.time() - self.last < 2:
            return
        self.last = time.time()
        body = {"op": "enhance_video", "label": f"{self.label}: {min(99, round(100 * done / max(1, self.total)))}%",
                "step": 0, "total": 0, "updated_ms": int(self.last * 1000)}
        try:
            tmp = self.path.with_suffix(".json.tmp")
            tmp.write_text(json.dumps(body), encoding="utf-8")
            os.replace(tmp, self.path)
        except OSError:
            pass


def too_long(args, minutes: float) -> dict | None:
    if minutes <= args.max_minutes or args.accept_slow:
        return None
    return {
        "ok": True,
        "done": False,
        "estimate_minutes": max(1, round(minutes)),
        "message": f"This would take about {max(1, round(minutes))} min on this computer. Tell the user, and if they are fine with it run it "
        "again with accept_slow: true. A shorter clip or a smaller size is quicker.",
    }


def need_gpu(what: str) -> None:
    if not find_gpu():
        raise RuntimeError(f"{what} needs a graphics card, and none was found on this computer.")


# ------------------------------------------------------------------ the jobs


def upscale(args, src: Path, meta: dict, out: Path) -> dict:
    need_gpu("AI upscaling")
    short = min(meta["w"], meta["h"])
    target = SHORT_EDGE[args.to]
    if short >= target:
        raise RuntimeError(f"This video is already {meta['w']}x{meta['h']}, which is {args.to} or larger.")
    factor = max(2, -(-target // short))
    if factor > 4:
        raise RuntimeError(f"{meta['w']}x{meta['h']} is too small for {args.to}: past 4x the detail is invented. Use a smaller size.")
    ratio = target / short
    final = (round(meta["w"] * ratio / 2) * 2, round(meta["h"] * ratio / 2) * 2)
    tool = esrgan()
    # The two photo models only make 4x; the encoder brings that down to the size asked for.
    model, scale = {
        "natural": ("RealESRGAN_General_WDN_x4_v3", 4),
        "detail": ("realesrgan-x4plus", 4),
        "animation": ("realesr-animevideov3", factor),
    }[args.look]

    def command(a: Path, b: Path, _n: int) -> list[str]:
        exe = str(next(tool.glob("realesrgan-ncnn-vulkan*")))
        return [exe, "-i", str(a), "-o", str(b), "-n", model, "-s", str(scale), "-f", "jpg", "-j", "2:2:6", "-m", str(tool / "models")]

    total = round(meta["duration"] * meta["fps"])
    with ThreadPoolExecutor(6) as pool:
        batch = Batch(command, meta["w"], meta["h"], pool, final)
        minutes = seconds_per_frame(batch, src, meta, lambda n: n) * total / 60
        if stop := too_long(args, minutes):
            return stop
        enc = None
        progress, done, held = Progress(args.project_dir, "Upscaling on your graphics card", total), 0, []

        def flush():
            nonlocal done, held, enc
            for size, data in batch(held, len(held)):
                enc = enc or Encoder(out, size, final, meta["rate"], src if meta["audio"] else None)
                enc.write(data)
            done += len(held)
            held = []
            progress.at(done)

        for frame in frames_of(decode_cmd(src, meta), meta["w"], meta["h"]):
            held.append(frame)
            if len(held) == CHUNK:
                flush()
        if held:
            flush()
        if not enc:
            raise RuntimeError("No frames could be read from this video.")
        enc.close()
    return {"size": f"{final[0]}x{final[1]}", "from_size": f"{meta['w']}x{meta['h']}"}


def smooth(args, src: Path, meta: dict, out: Path) -> dict:
    import numpy as np

    need_gpu("Smoothing")
    w, h = meta["w"], meta["h"]
    times = args.slow if args.slow > 1 else max(2, round(60 / meta["fps"]))
    if args.slow <= 1 and meta["fps"] > 45:
        raise RuntimeError(f"This video already runs at {meta['fps']:.0f} fps.")
    num, den = meta["rate"].split("/")
    rate = meta["rate"] if args.slow > 1 else f"{int(num) * times}/{den}"
    tool = rife()

    def command(a: Path, b: Path, n: int) -> list[str]:
        exe = str(next(tool.glob("rife-ncnn-vulkan*")))
        return [exe, "-i", str(a), "-o", str(b), "-m", str(tool / RIFE_MODEL), "-n", str(n), "-f", "%08d.jpg"]

    def small(frame: bytes):
        a = np.frombuffer(frame, np.uint8).reshape(h, w, 3)[:: max(1, h // 48), :: max(1, w // 48)]
        return a.astype(np.int16)

    total = round(meta["duration"] * meta["fps"])
    with ThreadPoolExecutor(6) as pool:
        batch = Batch(command, w, h, pool)
        minutes = seconds_per_frame(batch, src, meta, lambda n: n * times) * total / 60
        if stop := too_long(args, minutes):
            return stop
        enc = Encoder(out, (w, h), (w, h), rate, src if meta["audio"] and args.slow <= 1 else None)
        progress, done = Progress(args.project_dir, "Smoothing motion on your graphics card", total), 0

        def flush(frames: list[bytes], following: bytes | None):
            """New frames are drawn between neighbours, so the next chunk's first frame comes along,
            except across a cut, where blending two shots would show as a ghost."""
            nonlocal done
            given = frames + ([following] if following else [])
            if len(given) == 1:
                for _ in range(times):
                    enc.write(given[0])
            else:
                for _, data in batch(given, len(given) * times, len(frames) * times):
                    enc.write(data)
            done += len(frames)
            progress.at(done)

        held: list[bytes] = []
        last = None
        jump = 0.0
        for frame in frames_of(decode_cmd(src, meta), w, h):
            now = small(frame)
            if last is not None:
                diff = float(np.abs(now - last).mean())
                cut = diff > 28 and diff > 2.5 * jump
                jump = diff
                if cut or len(held) == CHUNK:
                    flush(held, None if cut else frame)
                    held = []
            last = now
            held.append(frame)
        if held:
            flush(held, None)
        enc.close()
    result = {"fps": round(meta["fps"] * (1 if args.slow > 1 else times), 2)}
    if args.slow > 1:
        result["slower_by"] = args.slow
        result["note"] = "Slow motion has no sound."
    return result


def run_ffmpeg(cmd: list[str], cwd: Path | None = None) -> None:
    got = quiet([find_bin("ffmpeg"), "-y", "-v", "error", *cmd], cwd=str(cwd) if cwd else None)
    if got.returncode != 0:
        raise RuntimeError(f"FFmpeg failed: {got.stderr.strip()[-300:]}")


X264 = ["-c:v", "libx264", "-preset", "fast", "-crf", "16", "-pix_fmt", "yuv420p", "-c:a", "copy", "-movflags", "+faststart"]


def stabilize(args, src: Path, meta: dict, out: Path) -> dict:
    window = {"light": 10, "medium": 20, "strong": 45}[args.strength]
    if not has_filter("vidstabdetect"):
        run_ffmpeg(["-i", str(src), "-vf", "deshake=rx=32:ry=32", *X264, str(out)])
        return {"method": "basic", "note": "This FFmpeg lacks vid.stab, so a simpler steadying was used."}
    with tempfile.TemporaryDirectory(prefix="zeiko_steady_") as tmp:
        run_ffmpeg(["-i", str(src), "-vf", "vidstabdetect=shakiness=7:accuracy=12:result=moves.trf", "-f", "null", "-"], Path(tmp))
        run_ffmpeg(
            ["-i", str(src), "-vf", f"vidstabtransform=input=moves.trf:smoothing={window}:optzoom=1:interpol=bicubic,unsharp=5:5:0.4", *X264, str(out)],
            Path(tmp),
        )
    return {"method": "vid.stab", "note": "The picture is zoomed slightly to hide the moving edges."}


def denoise(args, src: Path, meta: dict, out: Path) -> dict:
    level = {"light": "2:1.5:3:3", "medium": "4:3:6:4.5", "strong": "8:6:10:8"}[args.strength]
    run_ffmpeg(["-i", str(src), "-vf", f"hqdn3d={level}", *X264, str(out)])
    return {}


def clean_audio(args, src: Path, meta: dict, out: Path) -> dict:
    if not meta["audio"]:
        raise RuntimeError("This file has no sound.")
    tool = deep_filter()
    limit = {"light": "12", "medium": "24", "strong": "100"}[args.strength]
    with tempfile.TemporaryDirectory(prefix="zeiko_voice_") as tmp:
        wav, done = Path(tmp) / "voice.wav", Path(tmp) / "done"
        run_ffmpeg(["-i", str(src), "-vn", "-ar", "48000", "-c:a", "pcm_s16le", str(wav)])
        got = quiet([str(tool), "-D", "-a", limit, "-o", str(done), str(wav)])
        if got.returncode != 0 or not (done / "voice.wav").is_file():
            raise RuntimeError(f"Voice clean-up failed: {got.stderr.strip()[-300:]}")
        if meta["video"]:
            run_ffmpeg(["-i", str(src), "-i", str(done / "voice.wav"), "-map", "0:v:0", "-map", "1:a", "-c:v", "copy", "-c:a", "aac",
                        "-b:a", "256k", "-movflags", "+faststart", str(out)])
        else:
            shutil.copyfile(done / "voice.wav", out)
    return {}


JOBS = {"upscale": upscale, "smooth": smooth, "stabilize": stabilize, "denoise": denoise, "clean_audio": clean_audio}


def output_path(src: Path, args, meta: dict) -> Path:
    tag = {
        "upscale": args.to,
        "smooth": f"slow{args.slow}x" if args.slow > 1 else "smooth",
        "stabilize": "steady",
        "denoise": "clean",
        "clean_audio": "voice",
    }[args.task]
    ext = ".mp4" if meta["video"] else ".wav"
    out = src.with_name(f"{src.stem}_{tag}{ext}")
    n = 2
    while out.exists():
        out = src.with_name(f"{src.stem}_{tag}-{n}{ext}")
        n += 1
    return out


def main() -> None:
    ap = argparse.ArgumentParser(description="Enhance a video on this computer.")
    ap.add_argument("--task", required=True, choices=["check", *JOBS])
    ap.add_argument("--input")
    ap.add_argument("--project-dir")
    ap.add_argument("--to", choices=list(SHORT_EDGE), help="Default: 4k for HD footage, 1080p for smaller")
    ap.add_argument("--look", choices=["natural", "detail", "animation"], default="natural")
    ap.add_argument("--slow", type=int, choices=[1, 2, 4], default=1)
    ap.add_argument("--strength", choices=["light", "medium", "strong"], default="medium")
    ap.add_argument("--max-minutes", type=float, default=15)
    ap.add_argument("--accept-slow", action="store_true")
    args = ap.parse_args()
    out = None
    try:
        if args.task == "check":
            print(json.dumps(check()))
            return
        src = Path(strip_win_prefix(args.input or "")).resolve()
        if not src.is_file():
            raise FileNotFoundError(f"File not found: {src}")
        meta = probe(src)
        if not meta["video"] and args.task != "clean_audio":
            raise RuntimeError("This file has no video.")
        if meta.get("hdr") and args.task != "clean_audio":
            raise RuntimeError("This is an HDR video, and its colours would come out wrong. Convert it to standard colour (SDR) first.")
        if args.task == "upscale" and not args.to:
            args.to = "4k" if min(meta["w"], meta["h"]) >= 1080 else "1080p"
        out = output_path(src, args, meta)
        started = time.time()
        result = JOBS[args.task](args, src, meta, out)
        if result.get("done") is False:
            print(json.dumps(result))
            return
        after = probe(out)
        want = meta["duration"] * max(1, args.slow if args.task == "smooth" else 1)
        if abs(after["duration"] - want) > max(0.3, want * 0.01):
            raise RuntimeError(f"The result is {after['duration']:.1f}s instead of {want:.1f}s, so it was thrown away.")
        print(json.dumps({"ok": True, "done": True, "file": str(out), "took_seconds": round(time.time() - started), **result}))
    except Exception as exc:  # noqa: BLE001 - the caller needs JSON, not a traceback
        if out:
            out.unlink(missing_ok=True)
        print(json.dumps({"ok": False, "error": str(exc)}))
        sys.exit(1)


if __name__ == "__main__":
    main()
