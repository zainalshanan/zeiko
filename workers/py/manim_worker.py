#!/usr/bin/env python3
"""
VideoHarness Python Manim Motion Adapter.
Generates a brand-styled Manim Scene script for math/algorithm/diagram scenes.
"""

import json
import shutil
import subprocess
import sys
from pathlib import Path


def main():
    req = json.loads(sys.stdin.read())
    job_id = req["job_id"]
    project_dir = Path(req["project_dir"])
    payload = req.get("payload", {})
    scene = payload["scene"]
    brand = payload["brand"]
    dry_run = bool(payload.get("dry_run", False))

    scene_dir = project_dir / "scenes" / scene["id"]
    scene_dir.mkdir(parents=True, exist_ok=True)
    py_path = scene_dir / "scene.py"

    bg = brand["palette"]["background"]
    primary = brand["palette"]["primary"]
    accent = brand["palette"]["accent"]
    text_col = brand["palette"]["text"]
    title = scene["title"].replace('"', '\\"')
    prompt = scene["prompt"].replace('"', '\\"')
    duration_s = max(1.0, scene["duration_ms"] / 1000.0)

    script = f'''from manim import *

config.background_color = "{bg}"

class HarnessScene(Scene):
    def construct(self):
        title = Text("{title}", color="{text_col}", weight=BOLD).scale(1.1)
        subtitle = Text("{prompt[:72]}", color="{primary}").scale(0.45).next_to(title, DOWN, buff=0.4)
        underline = Line(LEFT * 3, RIGHT * 3, color="{accent}").next_to(subtitle, DOWN, buff=0.35)

        self.play(Write(title), run_time=0.8)
        self.play(FadeIn(subtitle, shift=UP * 0.2), Create(underline), run_time=0.7)
        self.wait({max(0.5, duration_s - 1.5):.2f})
'''
    py_path.write_text(script, encoding="utf-8")

    warnings = []
    artifact = str(py_path.relative_to(project_dir)).replace("\\", "/")

    if not dry_run and shutil.which("manim"):
        subprocess.run(
            ["manim", "-ql", "--media_dir", str(scene_dir / "media"), str(py_path), "HarnessScene"],
            check=False,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
    else:
        warnings.append("Generated Manim scene.py; install `manim` and run without --dry-run to render MP4.")

    resp = {
        "ok": True,
        "job_id": job_id,
        "provider": "manim",
        "outputs": {
            "artifact_path": artifact,
            "script_py": str(py_path),
        },
        "warnings": warnings,
    }
    sys.stdout.write(json.dumps(resp) + "\n")


if __name__ == "__main__":
    main()
