---
name: motion-craft
category: directing+motion-design
formats: ["16:9", "9:16", "1:1"]
best_for: Elevating explainer videos, UGC ads, documentaries, product demos, and montages from static slideshows into fluid, studio-grade films
---

# Cutroom Motion Craft & Directing Bible (`motion-craft`)

Every frame should look directed by a real film editor & motion-graphics studio (Vox, Kurzgesagt, Johnny Harris, Apple Keynote, top performance ad agencies)—never a PowerPoint slide deck with abrupt hard cuts and spammed SFX. Load this skill on demand alongside any visual style pack.

> **On-Demand Micro-Rules (load only what this shot needs via `read_skill`):**
> `motion-craft/rules/anti-ai-slop` · `motion-craft/rules/organic-motion` · `motion-craft/rules/maps-geo` · `motion-craft/rules/data-charts` · `motion-craft/rules/3d-and-mockups` · `motion-craft/rules/sound-design`

---

## 1. Show, Don't Label — The Anti-Slideshow Law

**The #1 AI motion-graphics trap ("Boxes of Words"):**
- Putting `[ 01 Thumb Tap ] -> [ 02 Radio Waves ] -> [ 03 Copper Wire ] -> [ 04 100-Color Ocean Laser ]` inside 6 plain rounded boxes is a **flowchart slide**, NOT an animated explainer.
- Repeating the same top-left kicker + title + centered card for 15 chapters held 25–50s each makes video feel static and lifeless.

**How real directors visualize ideas:**
1. **Depict the Physical Thing (Visual-First, Words Support):**
   - If the narrator says *"your tap became radio waves, crossed copper wire, turned into a hundred colors of laser light racing under an ocean"*, **animate the actual objects**: a phone screen lighting up → expanding RF wave rings → electrical pulses zipping along copper → multi-wavelength beams slicing through an ocean cross-section → illuminating a distant screen.
   - Fetch crisp open-source SVGs via **`fetch_icon`** (`{ queries: ["smartphone", "radio-tower", "cable", "satellite", "server"], prefix: "lucide" }`) or Wikimedia plates via **`fetch_wikimedia`**, or draw custom animated SVG illustrations, Manim diagrams, live UI captures, or connected image/video MCP assets.
   - Keep text minimal (2–5 words max as a crisp accent, NEVER overflowing its container). Let the visual illustration do 80% of the storytelling.
2. **Varied Shot Sizes in 2D/3D Space:** Deliberately alternate **Wide Establishing** (`zoom: 1.0`), **Medium Process** (`zoom: 1.2–1.5`), and **Macro Close-Up** (`zoom: 1.8–2.6` pushing *into* the mechanism).
3. **Zero Dead Frames (Ambient Motion):** Keep every beat alive with gentle `1.00x → 1.04x` camera drift, flowing signals, pulsing nodes, or subtle depth parallax.

---

## 2. Film Editing Grammar (Walter Murch's Rule of Six)

Great cuts are felt, not seen. Prioritize cuts in Murch's exact hierarchy:
1. **Emotion (51%)** & **Story (23%)** first—only cut when the thought or feeling shifts, never just to hit an arbitrary timer.
2. **Rhythm (10%)** — Match pacing to the content type (see Section 5).
3. **Eye-Trace (7%)** — Know where the viewer's eye lands at the end of Shot A (e.g., upper-right glowing node) and place the focal subject of Shot B near that exact quadrant so the eye never hunts across the frame.
4. **J-Cuts & L-Cuts (Audio Leads Visuals):** Let incoming audio/VO or ambient texture start `250–600ms` *before* the visual cut (`j_cut_ms`), or let the previous sound linger `250–500ms` *after* (`l_cut_ms`), so transitions glide seamlessly instead of feeling blocky.
5. **Cut on Action / Peak Velocity:** When cutting mid-motion, cut near peak velocity rather than waiting for an element to come to a dead stop.

---

## 3. Motion-Graphics Principles (`sdk/cutroom-motion.js`)

Include `<script src="../../../sdk/cutroom-motion.js"></script>` (or inline its helpers) and render at **30fps**:

1. **Spring Physics & Graph-Editor Curves:** Use `CutroomMotion.spring()` / `easeOutExpo` / `easeOutBack` (fast-out, smooth settle). Never use linear fades for entrances.
2. **Anticipation & Follow-Through:** Before a dramatic leap or punch-in, add a brief `1–2` frame pull-back; let hero objects overshoot slightly (`easeOutBack` or damped spring) and settle naturally.
3. **Staggered Overlapping Action:** Never reveal 5 elements at the same millisecond. Hero enters at `t0`, supporting nodes stagger `70–110ms` apart (`CutroomMotion.stagger(t, i)`), labels land last.
4. **Virtual Camera Choreography:** Drive multi-beat scenes through `new CutroomMotion.Camera([...])` to pan smoothly across a unified canvas and zoom into details instead of erasing the screen for a new slide.
5. **Figure-Ground Separation:** Maintain strong luminance contrast between foreground subjects/type and backgrounds (soft radial vignette, subtle `0.45–0.65` dark scrim over busy photography, crisp stroke hierarchy).

---

## 4. Seamless End → Start Transition Handoffs

Never hard-cut abruptly between two disconnected scenes (especially when scenes render in parallel). Design **every boundary `(Scene N end → Scene N+1 start)`** using one of four bridges:

1. **Element Carry-Through / Morph (Best for Explainers):** Carry ONE hero object or coordinate from Scene N's last frame onto Scene N+1's exact starting screen position—then scale, unfold, or morph it into the next concept.
2. **Directional Velocity Carry (`300–450ms`):** Scene N accelerates off-left (or zooms `1.0x → 1.25x`) over its final `350ms`; Scene N+1 catches that exact vector from right (or `0.85x → 1.0x`) using `CutroomMotion.transitionBridge()`.
3. **Compositor Transitions (`edit_plan.json`):** On `broll_clips`, set `transition_in: "fade" | "slide-left" | "slide-right" | "slide-up"`, `transition_out: "fade"`, and `transition_ms: 350` for smooth GPU-free compositor crossfades and directional pushes.
4. **Palette / Optical Bridge (`350–450ms`):** For light ↔ dark shifts, ramp background color smoothly via `CutroomMotion.lerpHex()` or overlap clips by `0.35–0.45s`.

---

## 5. Content-Type Directing Matrix

Adapt your grammar to the format—never force every video into one mold:

| Content Type | Hook (0–3s) | Visual Beat Rhythm | Audio & Music Balance | Visual Strategy |
| :--- | :--- | :--- | :--- | :--- |
| **Explainer / Visual Essay** | Concrete physical metaphor or surprising stakes | `3–6s` per visual shift | Voice king; BGM `16–22 dB` below voice + smooth ducking; `3–6` subtle SFX/min | Animated SVG illustrations (`fetch_icon`), virtual camera pan/zoom, archival plates (`fetch_wikimedia`), carry-through morphs |
| **UGC / Performance Ad** | Instant pattern-break visual + bold curiosity/pain line in `<2.5s` | `1.5–2.5s` attention resets | Punchy clear voice; upbeat bed `14–18 dB` below; crisp UI/pop SFX on proof moments | Authentic framing (don't over-polish into sterile corporate!), proof-first B-roll, clear single CTA, strict 9:16 safe zones |
| **Documentary / Case Study** | Archival tension + atmospheric sound bed (J-cut into VO) | `4–7s` deliberate builds | Cinematic dynamics; let pauses breathe; subtle foley & risers on reveals | High-res archival photography with Ken Burns drift, highlighter evidence cards, muted palette + restrained typography |
| **Product Demo / SaaS** | Show the finished magic outcome first, then how | `2.5–4.5s` UI beats | Clean studio VO; minimal tech pulse bed `18–22 dB` below; soft clicks/swooshes | Live web capture (`capture_url`), smooth cursor/UI zoom follow (`set_zooms`), spotlight callouts, zero tiny unreadable text |
| **Beat-Sync / Hype Montage** | Impact visual locked to downbeat `0.0s` | Beat-locked (`beat_detect`) `0.5–2.0s` | Music drives energy & drops—preserve full dynamic contrast! | Velocity ramps, match-cuts on movement, `whip-zoom` / `flash` / `rgb-split` accents synced to beats |

---

## 6. Safe Zones & Smart Caption Policy (Zero Double-Text Collisions)

- **Smart Caption Policy (Never Burn Blindly):**
  - **16:9 YouTube Explainers / Documentaries / Product Launches / Kinetic-Type Films:** Default **`burn_subtitles: false`**. Cutroom automatically exports a clean sidecar `.srt` (`renders/subtitles_*.srt`) for YouTube's CC toggle so animated motion graphics own the screen cleanly without doubling up text!
  - **9:16 Talking-Head Reels / TikToks / UGC Ads:** Default **`burn_subtitles: true`** (mute-scrolling viewers rely on captions) — choose the right preset (`hormozi-pop`, `karaoke-read`, `box-pill`, `viral-bounce`, `minimal-clean`, `editorial-sub`), **AND** pass `caption_suppress_ranges: [{ start_ms, end_ms }]` over any full-screen title card, kinetic-type beat, or heavy text overlay so words NEVER double up!
  - **Bespoke Typography:** You are NOT limited to ASS presets—when a piece calls for custom kinetic captions, set `burn_subtitles: false` and animate bespoke HTML/SVG typography synced to `words.json`. Always honor explicit user requests (*"no captions"* → `burn_subtitles: false`).
- **Vertical `9:16` (1080×1920 — TikTok / Reels / Shorts):**
  - Keep primary visuals, hero labels, and captions inside **`y: 250px .. 1400px`** and **`x: 80px .. 920px`**.
  - Top `~250px` is covered by search/tabs; bottom `~510px` is covered by caption/username/audio; right `~140px` is covered by like/comment/share icons.
- **Widescreen `16:9` (1920×1080 — YouTube / Desktop):**
  - Keep title-safe content within **`8%` horizontal (`154px`) and `8%` vertical (`86px`)** margins; leave bottom `12%` clear of scrub bars/captions.

---

## 7. Check-First Audio & Restrained Sound Design

1. **Measure Before Mixing (Never Mix Blind):** Run `ffmpeg -i <file> -af volumedetect -f null -` on voice, music, and SFX stems BEFORE choosing gains or ducking. Raw mic recordings often sit at `-30 dB` while mastered BGM sits at `-11 dB`—blind `volume=0.14` will drown the voice.
2. **Mix to Serve the Genre:** Don't flatten everything to one loudness formula. Keep speech intelligible in dialogue-driven edits; preserve dynamic drops and musical punch in montages/cinema.
3. **SFX Restraint (Zero Spam):** Sync SFX within **`±0.15s`** of a real visible motion event. If nothing moves, stay silent. Calibrate SFX volume to blend organically—subtle tactile cues sit below speech, never jarring or clipping.

---

## 8. Reference-Video Reverse Engineering (`analyze_reference`)

When the user supplies a reference video whose style they want to emulate, call **`analyze_reference`** (`{ input: "raw/ref.mp4" }`) BEFORE designing scenes:
- It writes **`qa/REFERENCE.md`** (exact aspect, fps, cut density, avg seconds/beat, static-hold %, average luma/saturation, audio LUFS/LRA) and **`qa/ref_contact.png`** (6-frame visual strip).
- Read `qa/REFERENCE.md` and visually inspect `qa/ref_contact.png` to capture the real pacing, palette, shot-size variety, typography placement, and transitions—then build original scenes matching that craft.

---

## 9. Mandatory Self-Measurement Gate

1. **Pre-Flight Scene Check (`preview_scene`):** Inspect `layout_warnings` (automated DOM overflow, viewport clipping, 9:16 safe-zone collisions, broken images, blank frames) and the 6-frame PNG strip BEFORE full 30fps renders.
2. **Final Render QA (`qa_guardrails` + Contact Sheet):** Verify:
   - `motion_activity`: Zero unintended static slideshow holds (`>= 6s`).
   - `pacing_rhythm`: Matches your content type (Section 5).
   - Visual review of `qa/contact_*.png`: Real illustrated visuals (not plain word boxes), clean eye-trace & safe zones, zero text clipping, and balanced audio.
