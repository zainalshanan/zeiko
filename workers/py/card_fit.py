#!/usr/bin/env python3
"""
Cutroom type-card fit (card_fit.py).

For a word that sits behind the speaker: measures how much of it the speaker's cut-out hides, and
how far the card has to move up so only the bottom of the word is tucked behind the head.

Prints one JSON object to stdout: {ok, covered, shift, covered_after, fits}; shift is a fraction of
the frame height (negative = up).
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys

from shot_sheets import find_bin, probe_video, strip_win_prefix

W = 270  # measuring resolution; the height follows the clip
SOLID = 128  # ignores soft shadows and matte fringe
MAX_COVERED = 0.18  # more than this and letters start to disappear
TUCK = 0.28  # how much of the hero word's letter height ends up behind the head
CAP = 0.72  # letter height as a fraction of font size
TOP_SAFE = 0.07


def alpha_frame(path: str, at: float, h: int):
    import numpy as np

    out = subprocess.run(
        [find_bin("ffmpeg"), "-v", "error", "-ss", f"{max(0.0, at):.3f}", "-i", path, "-frames:v", "1",
         "-vf", f"format=rgba,alphaextract,scale={W}:{h}", "-f", "rawvideo", "-pix_fmt", "gray", "-"],
        stdout=subprocess.PIPE,
    ).stdout
    if len(out) < W * h:
        return None
    return np.frombuffer(out[: W * h], np.uint8).reshape(h, W) >= SOLID


def covered(text, head, shift: int) -> float:
    """Share of the text hidden once it is moved by `shift` rows (negative = up)."""
    import numpy as np

    rows, cols = np.nonzero(text)
    moved = rows + shift
    inside = (moved >= 0) & (moved < head.shape[0])
    return float(head[moved[inside], cols[inside]].sum() / max(1, len(rows)))


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--text", required=True, help="rendered card (alpha .mov)")
    ap.add_argument("--matte", required=True, help="speaker cut-out over the same time (alpha .mov)")
    ap.add_argument("--hero-size", type=float, required=True, help="hero word font size, px at 1080 wide")
    ap.add_argument("--from-sec", type=float, required=True, help="when every line has landed")
    ap.add_argument("--to-sec", type=float, required=True, help="when the exit starts")
    args = ap.parse_args()
    try:
        import numpy as np

        text_path, matte_path = strip_win_prefix(args.text), strip_win_prefix(args.matte)
        meta = probe_video(__import__("pathlib").Path(text_path))
        h = int(round(W * meta["height"] / meta["width"]))
        start, end = args.from_sec, max(args.from_sec, args.to_sec)
        text = alpha_frame(text_path, (start + end) / 2, h)
        # The speaker moves: check the whole time the word is up and use the worst moment.
        heads = [alpha_frame(matte_path, start + (end - start) * k / 4, h) for k in range(5)]
        heads = [m for m in heads if m is not None]
        if text is None or not text.any() or not heads:
            raise RuntimeError("Could not read the card or the cut-out")

        now = max(covered(text, m, 0) for m in heads)
        shift = 0
        if now > MAX_COVERED:
            rows, cols = np.nonzero(text)
            left, right = cols.min(), cols.max() + 1
            tops = [int(np.nonzero(m[:, left:right].any(axis=1))[0][0]) for m in heads if m[:, left:right].any()]
            hero = args.hero_size * CAP * W / 1080
            shift = min(0, int(round(min(tops) + TUCK * hero - (rows.max() + 1))))
            # Keep nudging up if hair or a raised hand still hides too much, but stay in frame.
            limit = min(0, int(TOP_SAFE * h) - int(rows.min()))
            shift = max(shift, limit)
            while shift > limit and max(covered(text, m, shift) for m in heads) > MAX_COVERED:
                shift -= 1
        after = max(covered(text, m, shift) for m in heads)
        print(json.dumps({"ok": True, "covered": round(now, 3), "shift": round(shift / h, 4),
                          "covered_after": round(after, 3), "fits": after <= MAX_COVERED + 0.02}))
    except Exception as exc:  # noqa: BLE001 - the caller needs JSON, not a traceback
        print(json.dumps({"ok": False, "error": str(exc)}))
        sys.exit(1)


if __name__ == "__main__":
    main()
