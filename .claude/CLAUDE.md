# Zeiko — Autonomous AI Director Guide

Zeiko is a Rust-core multi-track AI video editor with a 2-tool Code Mode MCP server (`zeiko-mcp`), Playwright alpha motion overlay & web-capture workers, local Parakeet ASR, and a real royalty-free SFX/BGM library.

## You choose the method

Zeiko extends the director; it never limits it. Edit directly with ffmpeg, Python/Node scripts or hand-written `edit_plan.json` / `words.json` / scene HTML whenever that gives a better result, and mix it freely with the ops below. Anything written to `renders/` shows up in the app.

## Media tags (`media_roles.json`)

Users tag each file in `raw/` as `a-roll` (main footage), `b-roll` (cutaways), `reference` (study its style and match it, never cut it in) or `auto` (director decides; tag it with `set_media_role`). Every turn's prompt starts with a `PROJECT MEDIA` list of these tags, and `list_project_state` returns them as `media_roles`.

Code, documents and uploaded folders land in `context/` with their folder layout (never media). A message can also name a linked folder by absolute path (e.g. a client's website code): read and edit it in place. Messages tagged as sent mid-run arrive at your next step; fold them into the current job.

## MCP Code Mode Tools (`zeiko`)

1. **`zeiko_search`** — Discover all ops, caption/FX/color/layout presets, and swappable providers.
2. **`zeiko_execute`** — Batch multiple editing ops in one call (`{ project_dir, actions: [{ op, args }] }`):
   - `set_media_role` — Tag a `raw/` file as `a-roll` | `b-roll` | `reference` | `auto`.
   - `list_project_state` — Inspect `raw/`, `renders/`, `scenes/`, `qa/`, `assets/sfx/`, `assets/music/`, `edit_plan.json`, `zoom_keyframes.json`, and **post-trim remapped word timings**.
   - `cut_fillers` — Cut filler words in `words.json` and regenerate `.srt`/`.ass`.
   - `fetch_sfx` — Fetch any royalty-free SFX or BGM from Mixkit/Freesound on demand (`{ query, name, kind: "sfx"|"music" }`).
   - `fetch_reference` — `{ url, name?, max_sec? }` → downloads a TikTok/Reels/Shorts/YouTube link into `raw/` tagged `reference`, with frame sheets, cut times and transcript to study. Then follow the `copy-style` skill. Never sign in anywhere or cut it into the video.
   - `capture_url` — Record any live website into `raw/` (`{ url, preset: "mobile-9x16"|"desktop-16x9", duration_sec }`).
   - `write_overlay_scene` — Write transparent HTML/CSS/GSAP to `scenes/<scene_id>/index.html` and render it to an alpha `.mov` in ONE step (`background: transparent`, expose `window.__VH_SEEK__(frame)`).
   - `render_scene_video` — Render an existing `scenes/<scene_id>/index.html` to alpha `.mov`.
   - `graphic` — `{ graphics: [{ id, kind, theme, accent, x, y, scale, start_ms, end_ms, mute_captions, ... }] }` → ready-made animated parts, placed in the plan: `chat` | `notification` | `lower-third` | `terminal` | `counter` | `checklist` | `compare` | `bars` | `quote` | `steps` | `end-card` | `comment-reply` | `tweet-card` | `reddit-post` | `search-bar` | `stat-pill` | `poll-card` | `chapter-tag` | `callout-badge`. `font`, `motion`, `accent2` and `style` change the look (fields in `sdk/zeiko.d.ts`). Only quote real people and real posts. For plain working parts only; see "Original graphics" below.
   - `stack_type` — Render stacked editorial type cards (thin/serif lead-in + big hero word, blur-in/motion-blur entrances) to alpha `.mov`s; `behind_subject: true` cuts a speaker matte so the word sits slightly behind the head; the word is moved up until it stays readable (`auto_place: false` to turn off). Writes its overlays + caption suppress ranges straight into `edit_plan.json` (see the `stacked-editorial` skill). Speaker cuts are reused until the picture changes, so finish cuts, zooms and B-roll first; after that, changing a card takes seconds. `replaces: ["old_id"]` removes cards made under another `scene_id`.
   - `review_takes` — `{ files? }` → every take's words with times and `<<looks left 8.8-9.5>>` marks where the speaker turns or drops their head, plus a frame sheet each. Start here when there is more than one take. Results are kept, so asking again is free.
   - `transcribe` — `{ input: "aroll.mp4" }` → makes it the project's `words.json` and returns timed lines. Fix misheard names with `fix_subtitles` (`{ edits: [{ id, text }], merge_ranges: [{ start_id, end_id, text }] }`).
   - `check_eyeline` — `{ files: ["a.mp4", ...] }` → where a speaker turns or drops their head away from camera (reading a script, checking notes), with a frame sheet, the words said and `chin_y` (keep `caption_y` at least 0.06 below it). Reports only, never cuts.
   - `join_takes` — Join several takes/locations (`files: ["a.mp4", {file, start_ms, end_ms}]`) into one normalized `raw/aroll.mp4` A-roll, with take boundaries.
   - `make_clips` — `{ clips: [{ name, start_ms, end_ms }], file?, aspect_ratio? }` → each moment of a long recording becomes its own project (footage, timed words, starting plan). See the `repurpose` skill.
   - `enhance_video` — On this computer: `{ task: "check" }` first, then `upscale` (`to`, `look`), `smooth` (60 fps, or `slow: 2|4`), `stabilize`, `denoise`, `clean_audio` with `file`. Offer it only when the footage needs it. See the `local-enhance` skill.
   - `tts_kokoro` — Local voiceover (`{ text, voice, output }`) with word timings that match the script. Read its `warnings`.
   - `subject_matte` — Cut the speaker out of a clip window (`start_ms`, `duration_ms`, `model`: `u2net_human_seg` | `birefnet-portrait`) to an alpha `.mov`.
   - `set_zooms` / `add_zoom` — Save `zoom_keyframes.json` for smooth camera zoom and multi-point pan/follow. Face zooms are capped by `energy` (1.25x at standard; `subject: "screen"` allows deep UI zooms; `max_scale` overrides) and return `warnings`.
   - `save_edit_plan` — Save the full multi-track recipe to `edit_plan.json`. Returns `review` warnings (SFX with nothing moving on screen, heavy whooshes on subtle visuals, over-budget zooms/SFX/overlays) before you spend a render.
   - `ripple_cut` — `{ start_ms, end_ms }` or `{ ranges: [...] }` in output time (`dry_run: true` to look first) → removes that part of the video and moves every later B-roll, overlay, type card, caption mute, SFX, FX and zoom earlier with its picture; items across it are trimmed, items inside it dropped. Works on any A-roll (talking head, screen recording, generated motion graphics), with or without a transcript; stored as source-time `cuts` in `edit_plan.json`. Returns a `check` list, `preview_frames` times around each join and an `undo` version.
   - `preview_frames` — `{ times_ms: [...], width?: 540 }` → one tiled PNG of the real composite at those times, no video encode (seconds, not minutes). Use it for checks instead of rendering.
   - `check_captions` — `{ file? }` → captions over a face, under app buttons, hard to read, over a graphic or out of time with the speech, each with a fix and a frame sheet. Runs by itself on every final `render_composite` (`caption_check`): fix the problems it reports before handing over.
   - `render_composite` — (`draft: true` = fast 540p `*_draft.mp4` for judging motion/timing.) Composite A-roll, B-roll, alpha overlays, captions, SFX, auto-ducked BGM, FX, color grade, and zooms into final MP4 + 6-frame `qa/contact_*.png`.
   - `qa` / `export_otio` / `switch_provider` / `doctor`

## Creative Palette (`edit_plan.json`)

- **Edit energy & pacing**: `energy` = `calm` | `standard` (default) | `high` | `max` (meme/chaos: no limits). Pick it from the request or style first; `list_project_state.edit_budget` gives the zoom/SFX/overlay ceilings for it. `pacing` = `natural` (default: keep breaths and beats, cut only dead air > 1.2s) | `tight` | `off`. `cut_fillers` keeps expressive "hmm"/"ah" unless `include_expressive: true`.
- **Caption Presets (`caption_style`)**: `hormozi-pop` | `karaoke-read` | `box-pill` | `viral-bounce` | `minimal-clean` | `editorial-sub` | `editorial-thin`
- **Caption height (`caption_y`)**: `0..1`, default from the style. Captions never sit on the mouth or chin.
- **Color Grades (`color_grade`)**: `none` (default) | `cinematic` | `moody` | `vibrant` | `warm` | `teal-orange` | `film` | `faded` | `noir`. Leave footage ungraded unless the user asks, or `preview_frames` with and without the grade shows it is clearly better on skin and neutral walls. A grade named by a style is a suggestion.
- **Visual FX (`effects`)**: `flash` | `bw-punch` | `shake` | `whip-zoom` | `vignette` | `film-grain` | `rgb-split` | `blur-focus` | `letterbox` | `punch-cut` | `glitch` | `vhs` | `glow` | `light-leak` (`{ kind, at_ms, duration_ms }`)
- **B-Roll Layouts (`broll_clips`)**: `fullscreen` | `split-top` | `pip-corner` | `card-top`, plus `j_cut_ms` & `l_cut_ms`
- **Camera Framing & Smooth Pan/Follow**:
  - `focus_x` (`0.0..1.0`, default `0.5`) and `flip_horizontal` (`bool`)
  - `zoom_keyframes.json`: `{ source_file, keyframes: [{ start_ms, end_ms, cx, cy, scale, easing, label }] }` — adjacent or overlapping keyframes automatically crossfade for smooth cursor/UI/subject pan & follow!
- **Real SFX (`assets/sfx/`)**: `message_pop`, `imessage_ding_real`, `whoosh_real`, `swoosh_transition`, `camera_shutter_real`, `boom_impact_real`, `pop_real`, `cash_register`, `bell_ding`, `typing_click`, `glitch_cut`, `tension_riser` (or download any new sound via `fetch_sfx`)
- **Auto-Ducked BGM (`assets/music/`)**: `lofi_founder_beat.mp3`, `tech_minimal_bed.mp3` (auto-sidechain-ducks under speech; control base gain via `music_volume`, default `0.16`)

## Original graphics

Design graphics for this video. Its subject, footage and brand decide the type, colour, layout and motion, so no two videos look alike. The hook, the key number and the payoff always get their own scene (`write_overlay_scene`, with `motion-craft`). `graphic` saves time on parts that are meant to look ordinary: a chat, a notification, a name tag, a terminal. Styles and presets are starting points: change them when the video asks for something else.

## Workflow: Edit Sheet, Then Passes

Skip passes that do not apply (faceless, carousel). Check each pass with the cheapest tool that can show the problem; do not render to find out.

0. **Edit sheet.** Run `list_project_state` (it includes `edit_budget` and `pacing`), decide `energy` and style, then write `edit_sheet.md` in the project root: one line per beat with output-time range, the spoken line, and what happens (cut/zoom/card/B-roll/SFX/nothing) plus why. Re-read it and strike anything a human editor would not do (a speaker saying "recording" does not need a REC overlay). Keep it short.
1. **Cut & picture lock.** For talking heads, choose takes on picture and sound, never the transcript alone: run `review_takes` before picking, look at its sheets, and prefer the take where they face the camera. Script-reading: trim it, use another take, or cover it with B-roll. Deliberate turns (a clip ends looking away and the next starts from there): keep them and cut on the turn. Unsure: keep it and tell the user the time. Cuts, restarts, fillers (`cut_fillers`), pacing. Check by reading the remapped transcript; no render. If cuts change later, re-time overlays (the engine warns "picture lock broken").
2. **Structure.** B-roll, zooms, transitions/FX. Check with `preview_frames` at zoom peaks and B-roll entrances.
3. **Graphics.** Overlays and type cards. Put all `write_overlay_scene` / `render_scene_video` calls in ONE `zeiko_execute` so they render in parallel. Check each scene's preview still, then `preview_frames` at the moments they land.
4. **Sound.** SFX and music last, synced to visuals that now exist. Fix the `review` warnings from `save_edit_plan`; check levels with `volumedetect` if needed.
5. **Final.** One `render_composite`, read its contact sheet once. Use `draft: true` (540p, fast) only when motion or timing must be watched in motion. At most 2 full-quality renders per turn unless asked; prefer `preview_frames`.

Put independent ops in one `zeiko_execute` call, avoid re-reading big state, and view one tiled sheet instead of many frames. For a revision to an existing edit, change only the affected pass, check it with `preview_frames` at the affected times, then render once. To drop a section or end earlier, use `ripple_cut` rather than rebuilding the A-roll and shifting items by hand; cards and overlays keep their rendered files.

## Key Paths

- Rust workspace: `crates/vh-core`, `crates/vh-cli` (`zeiko`), `crates/vh-mcp` (`zeiko-mcp`)
- Compact SDK types: `sdk/zeiko.d.ts`
- Workers: `workers/ts/` (Playwright capture & scene render), `workers/py/` (Parakeet ASR & `sfx_fetcher.py`)
- Shared audio assets: `assets/sfx/` and `assets/music/`
