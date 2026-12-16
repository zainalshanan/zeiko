---
name: documentary-v1
category: mini-documentary
formats: ["16:9", "9:16"]
best_for: Fast-paced mini-documentaries, founder/brand case studies, investigative stories, and evidence-backed essays with a 12.5fps montage hook and cohesive film grading
---

# Documentary V1 (Found-Footage Evidence + 12.5fps Montage Hook)

A kinetic, journalism-meets-cinema storytelling format (`16:9` YouTube or `9:16` vertical documentary) built for Cutroom. Opens immediately with an **Editor V2 12.5fps picture montage hook** over live narration from frame 0, then drives forward with rapid `0.6–1.5s` evidence cuts, highlighted headlines/documents, cohesive film color grading, and `beat_detect` song-drop alignment.

---

## 1. Visual Design Tokens

| Token | Value | Usage |
| :--- | :--- | :--- |
| Cohesion Film Grade | Subtle warm-amber highlights, deep desaturated slate shadows, `8%` fine 35mm grain, lifted subtle blacks | Unifies mixed archival, news, and webcam footage into one film world |
| Evidence Paper Highlight | `#FDE047` (marker yellow) or `#D22836` (editorial red) at `35–45%` multiply blend | Animated highlighter sweeps across real articles, quotes, and receipts |
| Archival Matte Ground | `#0C0D10` | Behind floating document cutouts, timelines, and map overlays |
| Typography | `Playfair Display` / `Georgia` (chapter & quote serifs), `Inter` Bold (data callouts), `JetBrains Mono` (dates, locations, source tags) | Crisp documentary authority |

---

## 2. The Editor V2 12.5fps Montage Hook (Frames 0 -> First Beat)

- **Voice Starts Immediately (Frame 0):** Never waste the first 2 seconds on a slow fade-in or logo intro. Narration begins at `t = 0.00s`.
- **12.5fps Rapid Evidence Burst (`~2.4 frames/image` at 30fps, lasting `1.5–2.8s`):**
  - Rapid-fire 18–30 curated archival photos, newspaper clippings, maps, or product frames fetched via `fetch_wikimedia` or extracted from project evidence.
  - Apply subtle center alignment (faces/headlines eye-locked to the exact same center point so the rapid cut feels hypnotic, not chaotic).
  - Layer crisp mechanical camera shutters (`assets/sfx/gym_shutter_1.wav`..`gym_shutter_4.wav`) synced to every 2nd–3rd frame + a clean sub-hit (`assets/sfx/boom_impact_real.mp3`) as the montage resolves into Scene 1 right on the musical drop!

---

## 3. Fast Evidence Storytelling (`0.6–1.5s` Rhythm)

- **Show Proof For Every Claim:** Whenever the narrator mentions a year, place, person, dollar figure, or turning point, cut to tangible visual proof within `0.3s`:
  - **Archival Photos & Engravings:** Pulled via `fetch_wikimedia` (sequentially, with `IMAGE_CREDITS.md` logged), given slow `1.00x -> 1.08x` motion push and subtle depth-of-field parallax.
  - **Highlighted Headline Cards (HyperFrames):** Real article/quote excerpt on warm paper with a yellow/red marker stroke drawing directly across the key sentence (`stroke-dashoffset` / `clip-path` wipe over `0.35s`) as the narrator reads those exact words.
  - **Timeline & Counter Overlays:** Monospace year ticker (`2019 -> 2026`), clean map pin drops, and uncluttered stat counters (`0 -> 14,200`) anchored cleanly in safe corners.
- **Cut Duration Rhythm:** Average `0.6–1.5s` per visual evidence beat during rising tension; deliberately stretch to `2.5–4.0s` on the emotional reveal or speaker close-up so pacing breathes instead of exhausting the viewer.

---

## 4. Music Drop Alignment (`beat_detect`) & Sound Design

1. Run `beat_detect` on the documentary score/track to find exact downbeats, tension builds, and the primary **song drop**.
2. Align the end of the 12.5fps montage hook (and every major Act I -> Act II -> Act III chapter pivot) to land within `<= 1 frame` of a musical downbeat or drop.
3. **Foley Layering:**
   - Montage shutter clicks: `assets/sfx/gym_shutter_1.wav`..`4.wav` (`-14 dB`)
   - Highlighter sweep / paper slide: `assets/sfx/swoosh_transition.mp3` (`0.22`)
   - Date / stat typewriter ticks: `assets/sfx/typing_click.mp3` or `assets/sfx/papercut_click_1.wav` (`0.24`)
   - Act pivot / reveal impact: `assets/sfx/boom_impact_real.mp3` (`0.38`, max 2–3 per video)
   - Duck score cleanly beneath narration (`-16 dB` to `-14 dB` under voice, swelling briefly by `+4 dB` in 1-second narrative pauses). Master `-14 LUFS`.

---

## 5. Cohesion Grading & QA (`qa_guardrails`)

- **Color Cohesion Pass:** Apply one consistent LUT/grade (`eq` + subtle split-tone + uniform film grain) across all sourced stills and B-roll so modern screenshots and 1970s archival photos belong to the same documentary.
- **Visual Verification:** Run `shot_sheets` on any B-roll before cutting, run `qa_guardrails` before final export, and verify every source citation/credit is accurate and privacy-safe (blur or anonymize private client PII unless explicitly cleared).
