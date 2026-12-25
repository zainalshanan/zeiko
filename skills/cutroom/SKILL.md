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

## Working in passes (edit sheet first)
Write `edit_sheet.md` before building anything (one line per beat: output time, spoken line, what happens, why; strike what a human editor would not do), then work in passes and check each one cheaply:
1. **Cut & lock** (`cut_fillers`, retakes, pacing): check the remapped transcript text. If cuts change later, re-time overlays ("picture lock broken").
2. **Structure** (B-roll, zooms, FX): `preview_frames {times_ms, width?}` returns one tiled PNG of the real composite, no encode.
3. **Graphics** (overlays, type cards): all `write_overlay_scene` / `render_scene_video` in ONE `cutroom_execute` (they render in parallel); check scene previews, then `preview_frames`.
4. **Sound** last: SFX and music; fix `save_edit_plan` `review` warnings.
5. **Final**: one `render_composite`, read the contact sheet once. `draft: true` (540p) only to watch motion. Soft cap of 2 full renders per turn.
Revisions: change only the affected pass, `preview_frames` at those times, render once. Skip passes that do not apply (faceless, carousel).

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
