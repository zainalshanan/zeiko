---
name: screenshare-longform
category: youtube-demo
formats: ["16:9"]
best_for: 16:9 YouTube tutorials, SaaS product walkthroughs, AI workflow demos, developer logs, and client build showcases with traveling-camera choreography
---

# Screenshare Longform (16:9 Traveling-Camera & Interactive UI Demos)

A refined, Screen Studio / Linear-grade 16:9 (`1920x1080`, 30fps) YouTube format for technical walkthroughs, product demos, and founder tutorials. Replaces jarring webcam/screen hard cuts with a **12-frame traveling-camera morph** across three spatial states over a calm, breathing dot-field studio ground, paired with programmatic UI zoom-ins and crisp scripted interactive demos.

---

## 1. Visual Design Tokens

| Token | Value | Usage |
| :--- | :--- | :--- |
| Studio Ground | `#0B0E14` (dark mode) or `#F4F5F7` (light mode) | Breathing dot-field canvas behind floating windows |
| Breathing Dot Field | `28px` radial dot matrix (`rgba(255,255,255,0.08)` on dark, `rgba(15,23,42,0.09)` on light) | Slow sinusoidal opacity/scale pulse (`6s` cycle) so static screens never feel dead |
| Window Bezel | `18px` corner radius, `1px` crisp hairline border, deep soft shadow (`0 40px 90px rgba(0,0,0,0.45)`) | Frames screen recordings & live HTML interactive demos |
| Accent Focus Ring | Brand `accent_color` (default `#34D399` or `#60A5FA`) | Active click ripples, keystroke badges, callout highlights |
| Typography | `Inter` (UI titles & callout tags), `JetBrains Mono` (shortcuts, terminal lines, file paths) | Clean developer/product clarity |

---

## 2. The 12-Frame Traveling-Camera Choreography

Never jump-cut awkwardly between webcam and screen recording. Animate the camera container's `x`, `y`, `width`, `height`, and `border-radius` over **12 frames (`0.40s` at 30fps)** using `cubic-bezier(0.22, 1, 0.36, 1)` across three canonical states:

1. **State A — Full-Frame Speaker (`1920x1080`, `radius: 0`):**
   - Use for the opening hook (`0–8s`), high-level strategic pivots, story beats, and closing CTA.
2. **State B — Half-Screen Split (`50/50` or `42/58` side-by-side over dot-field ground):**
   - Speaker card smoothly glides to the left (`x: 56, y: 120, w: 740, h: 840, radius: 22px`) while the live UI/diagram card glides in on the right (`x: 828, y: 120, w: 1036, h: 840, radius: 22px`).
   - Best when explaining an architecture diagram, comparing before/after metrics, or introducing a screen before diving into clicks.
3. **State C — Corner PiP + Hero Screen (`1680x945` centered floating screen + `320x210` speaker card):**
   - Speaker glides cleanly to bottom-left or bottom-right corner (`margin: 36px`, `radius: 20px`, subtle elevation shadow), automatically shifting corners whenever cursor action approaches that quadrant!

---

## 3. Programmatic Zooms & Scripted Interactive UI Demos

- **Programmatic Loom-Style Zooms (`add_zoom` / `apply_zooms`):**
  - Whenever clicking a small button, typing a command, or reading a table row, smoothly zoom (`1.35x–1.75x`, ease-in-out `0.45s`) centered on `(cx, cy)` of the target UI element, hold while explaining, then glide back to `1.0x`.
- **Scripted Interactive UI Demos (HyperFrames):**
  - Instead of squinting at blurry 720p screen captures for crucial workflows, recreate key moments as crisp vector HTML/CSS HyperFrames scenes on the breathing dot-field ground:
    - Smooth bezier mouse cursor glide + translucent click ripple.
    - Keystroke shortcut pill (`Ctrl + K`) popping cleanly at bottom-center.
    - Animated code diff / terminal output lines typing in sync with speech.
    - Clean callout highlight boxes dimming the rest of the window (`rgba(0,0,0,0.45)` spotlight cutout).

---

## 4. Audio & Pacing Discipline

- **Clean Voice First:** Trim awkward pauses and filler words (`cut_fillers`) while preserving natural breathing rhythm for long-form comprehension.
- **Minimal Foley SFX:**
  - Traveling-camera state morph (only on major chapter shifts): soft `assets/sfx/swoosh_transition.mp3` (`0.20`)
  - Scripted UI click / shortcut pop: `assets/sfx/typing_click.mp3` or `assets/sfx/pop_real.mp3` (`0.24`)
  - Step complete / deployment success: `assets/sfx/ding_success.wav` (`0.28`)
  - Subtle background bed (`assets/music/tech_minimal_bed.mp3` at `0.08–0.10`), optionally fading out completely during dense technical explanations. Master `-14 LUFS`.
- **Chapter Cards:** For videos over 3 minutes, insert clean 1.8s dot-field chapter dividers (section number + crisp title) that double as YouTube timestamp anchors.

---

## 5. QA & Guardrails (`qa_guardrails`)

- Verify no PiP corner ever overlaps the active cursor, modal button, or terminal prompt.
- Ensure minimum readable font size inside zoomed screen captures (`>= 24px` effective rendered height at 1080p).
- Run `qa_guardrails` and inspect contact sheets at every state transition (`A -> B`, `B -> C`, `C -> A`) to verify smooth morph curves with zero black gaps.
