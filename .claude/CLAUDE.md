# Cutroom — Autonomous AI Director Guide

Cutroom (`VideoHarness`) is a Rust-core multi-track AI video editor with a 2-tool Code Mode MCP server (`cutroom-mcp`), Playwright alpha motion overlay & web-capture workers, local Parakeet ASR, and a real royalty-free SFX/BGM library.

## You choose the method

Cutroom extends the director; it never limits it. Edit directly with ffmpeg, Python/Node scripts or hand-written `edit_plan.json` / `words.json` / scene HTML whenever that gives a better result, and mix it freely with the ops below. Anything written to `renders/` shows up in the app.

## Media tags (`media_roles.json`)

Users tag each file in `raw/` as `a-roll` (main footage), `b-roll` (cutaways), `reference` (study its style and match it, never cut it in) or `auto` (director decides; tag it with `set_media_role`). Every turn's prompt starts with a `PROJECT MEDIA` list of these tags, and `list_project_state` returns them as `media_roles`.

## MCP Code Mode Tools (`cutroom`)

1. **`cutroom_search`** — Discover all ops, caption/FX/color/layout presets, and swappable providers.
2. **`cutroom_execute`** — Batch multiple editing ops in one call (`{ project_dir, actions: [{ op, args }] }`):
   - `set_media_role` — Tag a `raw/` file as `a-roll` | `b-roll` | `reference` | `auto`.
   - `list_project_state` — Inspect `raw/`, `renders/`, `scenes/`, `qa/`, `assets/sfx/`, `assets/music/`, `edit_plan.json`, `zoom_keyframes.json`, and **post-trim remapped word timings**.
   - `cut_fillers` — Cut filler words in `words.json` and regenerate `.srt`/`.ass`.
   - `fetch_sfx` — Fetch any royalty-free SFX or BGM from Mixkit/Freesound on demand (`{ query, name, kind: "sfx"|"music" }`).
   - `capture_url` — Record any live website into `raw/` (`{ url, preset: "mobile-9x16"|"desktop-16x9", duration_sec }`).
   - `write_overlay_scene` — Write transparent HTML/CSS/GSAP to `scenes/<scene_id>/index.html` and render it to an alpha `.mov` in ONE step (`background: transparent`, expose `window.__VH_SEEK__(frame)`).
   - `render_scene_video` — Render an existing `scenes/<scene_id>/index.html` to alpha `.mov`.
   - `stack_type` — Render stacked editorial type cards (thin/serif lead-in + big hero word, blur-in/motion-blur entrances) to alpha `.mov`s; `behind_subject: true` cuts a speaker matte so the word sits behind the head. Writes its overlays + caption suppress ranges straight into `edit_plan.json` (see the `stacked-editorial` skill).
   - `join_takes` — Join several takes/locations (`files: ["a.mp4", {file, start_ms, end_ms}]`) into one normalized `raw/aroll.mp4` A-roll, with take boundaries.
   - `subject_matte` — Cut the speaker out of a clip window (`start_ms`, `duration_ms`, `model`: `u2net_human_seg` | `birefnet-portrait`) to an alpha `.mov`.
   - `set_zooms` / `add_zoom` — Save `zoom_keyframes.json` for smooth camera zoom and multi-point pan/follow. Face zooms are capped by `energy` (1.25x at standard; `subject: "screen"` allows deep UI zooms; `max_scale` overrides) and return `warnings`.
   - `save_edit_plan` — Save the full multi-track recipe to `edit_plan.json`. Returns `review` warnings (SFX with nothing moving on screen, heavy whooshes on subtle visuals, over-budget zooms/SFX/overlays) before you spend a render.
   - `render_composite` — Composite A-roll, B-roll, alpha overlays, captions, SFX, auto-ducked BGM, FX, color grade, and zooms into final MP4 + 6-frame `qa/contact_*.png`.
   - `qa` / `export_otio` / `switch_provider` / `doctor`

## Creative Palette (`edit_plan.json`)

- **Edit energy & pacing**: `energy` = `calm` | `standard` (default) | `high` | `max` (meme/chaos: no limits). Pick it from the request or style first; `list_project_state.edit_budget` gives the zoom/SFX/overlay ceilings for it. `pacing` = `natural` (default: keep breaths and beats, cut only dead air > 1.2s) | `tight` | `off`. `cut_fillers` keeps expressive "hmm"/"ah" unless `include_expressive: true`.
- **Caption Presets (`caption_style`)**: `hormozi-pop` | `karaoke-read` | `box-pill` | `viral-bounce` | `minimal-clean` | `editorial-sub` | `editorial-thin`
- **Color Grades (`color_grade`)**: `cinematic` | `moody` | `vibrant` | `warm`
- **Visual FX (`effects`)**: `flash` | `bw-punch` | `shake` | `whip-zoom` | `vignette` (`{ kind, at_ms, duration_ms }`)
- **B-Roll Layouts (`broll_clips`)**: `fullscreen` | `split-top` | `pip-corner` | `card-top`, plus `j_cut_ms` & `l_cut_ms`
- **Camera Framing & Smooth Pan/Follow**:
  - `focus_x` (`0.0..1.0`, default `0.5`) and `flip_horizontal` (`bool`)
  - `zoom_keyframes.json`: `{ source_file, keyframes: [{ start_ms, end_ms, cx, cy, scale, easing, label }] }` — adjacent or overlapping keyframes automatically crossfade for smooth cursor/UI/subject pan & follow!
- **Real SFX (`assets/sfx/`)**: `message_pop`, `imessage_ding_real`, `whoosh_real`, `swoosh_transition`, `camera_shutter_real`, `boom_impact_real`, `pop_real`, `cash_register`, `bell_ding`, `typing_click`, `glitch_cut`, `tension_riser` (or download any new sound via `fetch_sfx`)
- **Auto-Ducked BGM (`assets/music/`)**: `lofi_founder_beat.mp3`, `tech_minimal_bed.mp3` (auto-sidechain-ducks under speech; control base gain via `music_volume`, default `0.16`)

## Standard Autonomous Workflow + Self-QA Loop

1. Run `list_project_state` to inspect clips, assets, and **remapped** post-trim word timings.
2. Cut filler words / mistakes in `words.json` if needed.
3. Capture live web B-roll (`capture_url`), fetch custom SFX/music (`fetch_sfx`), create alpha motion overlays (`write_overlay_scene`), and author smooth camera pan/zoom paths (`set_zooms`).
4. Save `edit_plan.json` (`save_edit_plan`) and render (`render_composite`).
5. **Self-QA Loop**: Open and visually inspect `qa/contact_*.png` (frames sit on the hook, zoom peaks and type cards; `qa_contact_times_ms` lists them). Check subject framing, caption safe zones, overlay readability, and B-roll layout. Fix any issue and re-render until clean.

## Key Paths

- Rust workspace: `crates/vh-core`, `crates/vh-cli` (`cutroom`), `crates/vh-mcp` (`cutroom-mcp`)
- Compact SDK types: `sdk/cutroom.d.ts`
- Workers: `workers/ts/` (Playwright capture & scene render), `workers/py/` (Parakeet ASR & `sfx_fetcher.py`)
- Shared audio assets: `assets/sfx/` and `assets/music/`
