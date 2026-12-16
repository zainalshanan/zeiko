---
name: gym-beat-sync
category: music-montage
formats: ["16:9", "9:16"]
best_for: 20-35 second music-driven gym, fitness, sports, travel, and high-energy lifestyle beat-synced montages with subject mattes and silhouette flashes
---

# Gym Beat-Sync (Beat-Locked Montage & Silhouette Flashes)

A high-impact, music-only montage style (`1920x1080` 16:9 default, `1080x1920` 9:16 optional) built around Cutroom's `beat_detect`, `shot_sheets`, `subject_matte`, and `qa_guardrails`. The subject stays cut out in full color in front of flickering black-and-white action plates, huge red display typography, and beat-locked glowing white silhouette flash transitions.

---

## 1. Visual Design Tokens

| Token | Value | Usage |
| :--- | :--- | :--- |
| Hero Word Accent | `#DE171A` | Single all-caps impact word (e.g. `DISCIPLINE`, `RELENTLESS`, `FOCUS`) |
| Silhouette Flash | `#FFFFFF` with soft outer bloom | 3–7 frame beat-locked transition announcing the next lift/shot |
| Color Grade | Deep teal-green shadows, crushed blacks, preserved warm skin tones (`desat: 0.12`) | Unified athletic cinema look across mixed lighting |
| Typography | `Anton` (`assets/fonts/Anton-Regular.ttf`) | Giant condensed display band behind the foreground subject |

---

## 2. Step-by-Step Cutroom Pipeline

1. **Shot Discovery via `shot_sheets`:**
   - Generate contact sheets from the raw workout/vlog footage via `shot_sheets` (showing 3 frames per detected shot + source timestamps).
   - **Visually inspect every sheet** and pick 15–30 clean action shots:
     - **Zero** talking-to-camera frames, burned-in captions, set labels, or logos. (If a corner logo exists, crop it cleanly with `zoom` + `center`.)
     - **Hook shot (Shot 1):** Wide/rear or side angle of a strong compound movement, full subject clearly lit, running ~3s cleanly.
     - **Matte-ready shots:** Pick clips where the subject fills `>= 50%` of frame height with clean background separation for white silhouette flashes and behind-subject devices.
     - **Texture breathers:** Mix in tight detail shots (barbell plates, chalk, grip, shoes, rack) between wide lifts for rhythm contrast.
2. **Beat Grid & Drop Selection via `beat_detect`:**
   - Run `beat_detect` on the chosen track (phonk, dark trap, or high-BPM electronic) to extract BPM, exact beat/half-beat timestamps, downbeats, and energy peaks.
   - Align the edit section (`20–30s`) so Beat 0 lands at `0.10s` (after 3 black lead-in frames) right on the hardest drop/section—never on a slow intro or breakdown.
   - Lock **every single cut and visual device** within 1 frame of a beat (`b12`) or half-beat (`b12.5`).
3. **Foreground Cut-Outs via `subject_matte`:**
   - Run `subject_matte` on every shot scheduled for a title band, B&W flicker plate, clone rise, or white silhouette flash.
   - Visually inspect the matte sheet: if a shot's cut-out fragments or drops limbs, move the flash/device to a cleaner shot instead of shipping a broken alpha mask.
4. **Signature Visual Devices (HyperFrames / Compositor):**
   - **Color-Over-B&W Title Hook:** Subject matte in full color in front -> horizontal band with huge `#DE171A` `Anton` word (`DISCIPLINE`) behind -> flickering high-contrast B&W training plates behind the band cycling on the beat.
   - **White Silhouette Flash Transition:** 3–6 frames of pure glowing white subject silhouette (derived from the incoming shot's `subject_matte`) immediately preceding the cut, optionally followed by a 1–2 frame color cut-out bridge over the outgoing shot.
   - **Geometric Cut Devices:** Vertical strip wipes (`left`/`right`), diagonal pivoting splits, 3-up side panels, locked-camera clone rise, stepped beat wipes ending cleanly on the downbeat, motion-blur whip pans, and an 18–29 frame outro band.

---

## 3. Sound Design (`assets/sfx/gym_*.wav`)

Layer crisp mechanical SFX strictly on beat-aligned transitions so they cut through the music without clipping (`-14 LUFS` master):

| Event | Asset | Level |
| :--- | :--- | :--- |
| Rapid B&W plate cuts & photo snaps | `assets/sfx/gym_shutter_1.wav` .. `gym_shutter_4.wav` | `-12 dB` (cycle 1–4) |
| White silhouette flash hit | `assets/sfx/gym_flash.wav` | `-10 dB` |
| Diagonal / stepped strip glitch | `assets/sfx/gym_glitch.wav` | `-12 dB` |
| B&W flicker texture / film grain beat | `assets/sfx/gym_static.wav` | `-16 dB` |
| Sub-beat rhythmic lead-in | `assets/sfx/gym_tick.wav` | `-14 dB` |

---

## 4. QA & Verification (`qa_guardrails`)

Run `qa_guardrails` plus inspect a 10-frame-interval contact sheet and cut-boundary sheet (max 3 refinement passes):
- Every cut lands within `<= 1 frame` of a detected beat/half-beat.
- Zero surviving source watermarks, captions, or talking-head frames.
- Every silhouette flash shows a crisp, recognizable full-body/upper-body silhouette.
- Hero display word remains legible behind the subject (adjust horizontal `center` offset if the lifter completely obscures the middle letters).
- Grade stays punchy—never muddy green (`teal <= 1.0`) or crushed into unreadable darkness.
