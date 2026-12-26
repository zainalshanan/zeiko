"""Checksum-verified downloads for the models and tools that Zeiko's Python workers fetch once."""

from __future__ import annotations

import hashlib
import os
import shutil
import subprocess
import sys
from pathlib import Path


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
