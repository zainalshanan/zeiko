---
name: video-harness
description: Agent playbook for driving VideoHarness (`vh` CLI or `vh-mcp` MCP server) to subtitle recordings, pick per-scene motion adapters, verify QA, and render videos.
---

# VideoHarness Agent Playbook

You are orchestrating **VideoHarness**, a Rust-core video pipeline with swappable TypeScript & Python workers.

## Core Rules

1. **Inspect before executing:** Call `vh_doctor` and `vh_list_providers` first so you know which runtimes (`node`, `python`, `ffmpeg`) and adapters are available on this machine.
2. **Subtitles first for existing recordings:** Run `vh_extract_subtitles` (or `vh subtitles --project <dir> --input <file>`) to produce `words.json`, `subtitles.srt`, and `subtitles.ass`. Never hardcode timestamps when you can anchor scenes to `word_id`s in `words.json`.
3. **Choose the right motion adapter per scene:**
   You are encouraged to mix motion adapters inside the same video via `vh_set_scene_animator`:
   - `html-gsap` — Fast, zero-framework Claude-Motion-style kinetic typography, overlays, and callouts (Apache 2.0).
   - `hyperframes` — Seekable GSAP compositions, animated diagrams, and layered parallax (Apache 2.0).
   - `remotion` — Complex React UI cards, code walkthroughs, Tailwind layouts, and reusable data templates.
   - `manim` — Equations, vectors, graphs, and 3Blue1Brown-style mathematical animations (requires Python).
4. **Never render blind:** Run `vh_qa_audit` before final export, and inspect generated HTML/keyframe previews whenever modifying layout or caption timing.
5. **Preserve human escape hatches:** Always keep `timeline.json` valid and offer `vh_export_otio` so the user can open the project in DaVinci Resolve or Premiere at any point.

## Standard Workflow

1. `vh_init_project` -> creates `harness.config.yaml`, `brand.json`, `storyboard.json`, `timeline.json`.
2. `vh_extract_subtitles` -> generates `words.json`, `subtitles.srt`, `subtitles.ass` from the recording (or imports an `.srt`).
3. Update `storyboard.json` with tight 3–6s beats anchored to `word_id`s, then call `vh_set_scene_animator` per scene (or `vh route-scenes` for auto-routing).
4. Call `vh_render_scene` for each scene.
5. Call `vh_qa_audit` and fix any `Error` or high-CPS caption warnings.
6. Run `vh render-plan --aspect 16:9` (and `9:16`) or `vh_export_otio`.
