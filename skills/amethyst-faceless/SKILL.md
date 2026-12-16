---
name: amethyst-faceless
category: motion-poster
formats: ["9:16", "faceless"]
best_for: Faceless voice-note or AI-narrated 9:16 Shorts, Reels, and TikToks styled as luminous lavender/violet editorial motion posters with 3D glass objects
---

# Amethyst Faceless (Lavender & 3D Glass Motion Posters)

A high-craft, **faceless-by-default** vertical (`1080x1920`, 30fps) motion-poster format rendered via Cutroom HyperFrames. Every spoken phrase gets its own tactile lavender/violet editorial poster: faint dashed grid, bold condensed italic serif display word wiping out of blur, crisp secondary sans lines appearing on exact word onsets, pre-rendered 3D Blender glass objects rising from below with motion blur, soft out-of-focus violet corner petals, and luminous white-bloom cuts.

---

## 1. Visual Design Tokens

| Token | Value | Usage |
| :--- | :--- | :--- |
| Lilac Page | `#EFEAF8` -> `#E4DCF5` subtle radial gradient | Primary poster ground |
| Pure White Page | `#FAF9FD` | High-key breath posters & bloom transitions |
| Deep Violet Stage | `#4C2A9B` -> `#2B1464` | Stage posters with descending 3D platform |
| Display Gradient | `#6B35DF` -> `#3B158A` | Hero italic serif display word (one word per poster) |
| Emergency Red | `#D9264B` | Max **2** red emphasis words per entire video |
| Secondary Sans | `#5C5470` (normal) / `#261E3A` (emphasized) | Supporting 3–6 word lines |
| Dashed Grid | `rgba(107, 53, 223, 0.14)`, `y: 360..940` | Subtle architectural backing behind hero objects |
| Typography | `Bodoni Moda` / condensed italic serif (display `150–210px`), `Inter` (sans `44–50px`) | Display line sits ~`62px` below its supporting sans line |

---

## 2. Audio Intake (Faceless Default)

1. **Voice Note / Clean Take:** Run transcription to get word-level timestamps (`words.json`) and verify every onset against the audio waveform.
2. **Script-Only Faceless Mode (`tts_kokoro`):** When the user provides a script instead of a recording, generate natural voiceover + aligned word timings locally via `tts_kokoro`—zero camera footage required.
3. **Sound Bed & Swells:** Use a soft ambient pad (`assets/music/tech_minimal_bed.mp3` ducked to `0.10–0.13`) plus subtle airy swells (`assets/sfx/swoosh_transition.mp3` at `0.24`) into each white-bloom cut and light tactile punctuation (`pop_real.mp3` / `papercut_boom_1.wav` low in the mix). Master to `-14 LUFS`.

---

## 3. Built-In 3D Glass & Silhouette Library

Use Cutroom's pre-rendered Blender glass assets directly in HyperFrames compositions (no Blender runtime needed at video render time):

- **3D Glass Objects (`assets/art/glass/`):** `gem.webp`, `crystal.webp`, `crown.webp`, `card.webp`, `zero.webp` (`$0`), `link.webp`, `play.webp`, `cursor.webp`, `timeline.webp`, `queen.webp`, `rook_black.webp` (see `assets/art/glass/CREDITS.txt`).
- **People Silhouettes (`assets/art/people/`):** `bust1.webp`..`bust5.webp` (highlight one silhouette in glowing violet to represent "the 1%" or standout idea) and `walk1.webp`..`walk3.webp` (winding crowd streams).

---

## 4. Motion Choreography & Composition Rules

- **Open On The Object:** Never start a poster with 0.5s of empty lavender page. The hero glass object enters within the first `0.1s` (rising from `y + 760px` over `0.6s` with `22px` motion blur, settling at `70–90%` of frame width centered beneath the display word).
- **Continuous Micro-Motion:** Every single frame must breathe—apply slow camera zoom drift (`vz: 0.012`), gentle sinusoidal object float, four-point specular glass glints, and drifting blurred violet corner petals.
- **White-Bloom Cuts:** Transition between posters by washing the frame to soft luminous white over `0.16s` and pulling the next poster back from `1.14x` scale out of the bloom. Allow **at most one** directional tilt/pan cut per video.
- **Reframes:** Punch closer (`1.16x–1.30x`) on the same poster 2–3 times per video when a sentence escalates.
- **Additional Visual Devices:** Descending violet platform stage, glowing ECG heartbeat line, self-drawing orbit arcs, dotted breakdown callout lines, exploded translucent glass UI panes, and phone frames showing the user's real product clips.
- **Optional Face Mode (Only When Requested):** Run `subject_matte` on a talking-head clip to place the speaker in crisp, un-recolored natural color (`z >= 20`) in front of the lavender grid, display typography, and 3D glass (`z < 20`). Ensure the matte cut-out reaches `y >= 1920` (bottom edge of frame) with no floating torso, and hold speaker presence to `55–70%` of the video.

---

## 5. Guardrails & Safe Zones

- **One phrase, one poster, one display word, one hero glass object.** Never exceed 6 small sans words on screen at once.
- **No black backgrounds** and no stray accent colors outside lavender/violet (+ max 2 red words).
- **Shorts/Reels Safe Zone:** Keep all typography inside the top `62%` of the frame (`y <= 1190`) and keep essential details out of the right `120px` below mid-frame.
- Run `qa_guardrails` and visually inspect a contact sheet of every poster right after its hero display word lands to verify zero overlap and zero cropped letters.
