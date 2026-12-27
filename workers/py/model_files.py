"""Checksum-verified downloads for the models and tools that Zeiko's Python workers fetch once."""

from __future__ import annotations

import contextlib
import hashlib
import os
import shutil
import subprocess
import sys
from pathlib import Path


if os.name == "nt":
    # onnxruntime-directml refuses a model whose data file is a link out of its folder. Read when
    # huggingface_hub is first imported, so import this module before onnx_asr.
    os.environ.setdefault("HF_HUB_DISABLE_SYMLINKS", "1")


def _unlink_cached_models() -> None:
    """Turn links in speech models downloaded earlier into real files (hard links: no extra space)."""
    from huggingface_hub.constants import HF_HUB_CACHE  # type: ignore

    for path in Path(HF_HUB_CACHE).glob("models--istupakov--*/snapshots/*/**/*"):
        if not path.is_symlink() or not path.is_file():
            continue
        real, tmp = path.resolve(), path.with_name(path.name + ".tmp")
        try:
            tmp.unlink(missing_ok=True)
            try:
                os.link(real, tmp)
            except OSError:
                shutil.copyfile(real, tmp)
            os.replace(tmp, path)
        except OSError as exc:
            print(f"couldn't unlink {path}: {exc}", file=sys.stderr)


def load_speech_model(name: str):
    """The onnx-asr model. What the libraries print goes to stderr: stdout carries the workers' JSON."""
    import onnx_asr  # type: ignore

    with contextlib.redirect_stdout(sys.stderr):
        if os.name == "nt":
            _unlink_cached_models()
        return onnx_asr.load_model(name)


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def fetch(url: str, dest: Path, sha256: str, label: str) -> Path:
    """Return `dest`, downloading it first if needed. A file is only put in place once it verifies."""
    if dest.is_file():
        return dest
    curl = shutil.which("curl")
    if not curl:
        raise RuntimeError(f"curl is needed to download {label}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    part = dest.with_name(f"{dest.name}.{os.getpid()}.part")
    print(f"Downloading {label}", file=sys.stderr, flush=True)
    try:
        proc = subprocess.run(
            [curl, "-fL", "--retry", "3", "--retry-delay", "2", "-sS", "-o", str(part), url],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        if proc.returncode != 0:
            detail = proc.stderr.decode("utf-8", errors="ignore").strip()
            raise RuntimeError(f"couldn't download {label}: {detail[-300:]}")
        if sha256_of(part) != sha256:
            raise RuntimeError(f"{label} didn't match its checksum, so it wasn't kept. Try again.")
        os.replace(part, dest)
    finally:
        part.unlink(missing_ok=True)
    return dest
