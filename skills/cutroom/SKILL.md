---
name: cutroom
description: Agent playbook for Cutroom (Rust-core AI video harness with Cloudflare-style Code Mode, Loom-style capture + programmatic AI zoom-ins, Parakeet subtitles, and swappable motion adapters).
---

# Cutroom Agent Playbook (Code Mode)

Cutroom uses **Cloudflare-style Code Mode** to save ~85% on context tokens:
- Instead of calling 15 individual MCP tools back-and-forth, call **`cutroom_search`** once to inspect the compact SDK (`sdk/cutroom.d.ts`), then batch your entire edit plan in a single **`cutroom_execute`** call!

## You choose the method
Cutroom ops are shortcuts, not a cage. Edit directly with ffmpeg, Python/Node scripts, or hand-written `edit_plan.json` / `words.json` / scene HTML whenever that gives a better result, and mix it freely with ops. Anything written to `renders/` shows up in the app.

## Media tags
Each file in `raw/` is tagged by the user in `media_roles.json` (shown by `list_project_state` as `media_roles`): `a-roll` (main footage), `b-roll` (cutaways), `reference` (study its style, pacing, captions and sound, never cut it in) or `auto` (you decide, and you can tag it with `set_media_role`). For a reference, run `analyze_reference` (out_dir `references/<name>/`), pull frames with ffmpeg and look at them, then match what makes it work.

## Example Single-Turn Batch Plan (`cutroom_execute`)
```json
{
  "project_dir": "projects/my-first-video",
  "actions": [
    { "op": "cut_fillers" },
    { "op": "set_scene_animator", "args": { "scene_id": "beat-01-hook", "animator": "html-gsap", "reason": "Fast 0-4s kinetic hook" } },
    { "op": "add_zoom", "args": { "source_file": "proof_example-com_9x16.mp4", "start_ms": 1500, "end_ms": 4800, "cx": 0.5, "cy": 0.35, "scale": 1.65 } },
    { "op": "apply_zooms", "args": { "source_file": "proof_example-com_9x16.mp4" } },
    { "op": "qa" }
  ]
}
```

## Available Motion Adapters (Choose Per Scene)
- `html-gsap` — Fast Claude-Motion-style kinetic typography & overlays (Apache 2.0)
- `hyperframes` — Seekable GSAP compositions & diagrams (Apache 2.0)
- `remotion` — React/TS UI cards, code blocks, data charts
- `manim` — Python math/geometry/algorithm animations (MIT)
