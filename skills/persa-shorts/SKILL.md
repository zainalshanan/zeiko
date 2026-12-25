---
name: persa-shorts
category: talking-head-short
formats: ["9:16"]
best_for: Fast-paced 9:16 creator Reels, TikToks, and Shorts combining full-bleed talking head, razor-sharp one-word captions, magazine-cover text behind the head, and head-breaking-card-edge PiP over real apps
---

# Persa Shorts (Full-Bleed Creator + Matte Text-Behind-Head + Head-Break PiP)

A modern, ultra-clean 9:16 (`1080x1920`, 30fps) creator short-form format engineered for maximum retention without noisy CapCut clutter. The creator stays full-bleed and confident in natural color, punctuated by fixed-line one-word captions, bold magazine-cover display words sandwiched **behind the speaker's head** via `subject_matte`, and real app/website cards where the speaker's head naturally breaks past the card's top border.

---

## 1. Visual Design Tokens

| Token | Value | Usage |
| :--- | :--- | :--- |
| Primary Caption Ink | `#FFFFFF` with subtle soft drop shadow (`0 4px 18px rgba(0,0,0,0.45)`) | One-word fixed-line caption anchor |
| Accent Highlight | Pull from `brand.json` (`accent_color`, e.g. `#34D399` or `#60A5FA`) | Key impact words & UI pointer accents |
| Behind-Head Display | `#F8FAFC` or brand primary, giant bold uppercase (`210–290px`) | Magazine-cover depth statements behind speaker |
| App / Proof Card Surface | `#0F1117` (dark UI) or `#FFFFFF` (light UI) with `28px` radius + soft shadow | Real screen captures, receipts, booking UI, charts |
| Typography | Clean geometric display sans (`Inter` Black / `Archivo` / `Anton` for behind-head) | High readability at phone viewing distance |

---

## 2. Core Visual Mechanics

### A. One-Word Fixed-Line Captions
- Extract word timings (`words.json`) first.
- Display **1 word at a time** (or tightly paired 2-word micro-phrases like `"$10k"`, `"in 24h"`) locked to a **single fixed baseline** (`y = 0.66–0.72` of height) so the viewer's eyes never hunt up and down the screen.
- Apply a crisp `60ms` pop (`scale: 0.92 -> 1.00`, `cubic-bezier(0.16, 1, 0.3, 1)`). Zero ugly opaque boxes or thick black cartoon outlines.
- Automatically hide the caption whenever a big behind-head title or full-width proof card occupies the focal zone.

### B. Big Display Text Behind Head (`subject_matte`)
- Reserve for **2–4 peak hook or punchline moments** per 60s video (never every sentence).
- Run `subject_matte` on those exact 1.5–3.5s windows.
- Composite 3 layers in HyperFrames:
  1. **Back:** Original full-bleed footage (optionally subtle `brightness(0.88)` backdrop contrast dip).
  2. **Middle:** Giant uppercase keyword(s) (`220–280px`, tight tracking `-0.04em`) rising smoothly (`translateY(40px -> 0)`) right across eye/forehead level (`y: 340..720`).
  3. **Front:** Crisp `subject_matte` foreground speaker in 100% natural color, overlapping the center letters so the depth parallax reads instantly.

### C. Head-Breaking-Card-Edge PiP Over Real Apps
- When showing a real app screen, website, booking flow, dashboard, or Loom-style capture:
  - Place the crisp app showcase card in the upper-middle safe zone (`y: 200..1180`, `width: 92%`, rounded `28px` corners, gentle 3D tilt or programmed zoom-in).
  - Position the `subject_matte` speaker in the lower third (`y: 1050..1920`) so the **top of the speaker's head breaks cleanly above the bottom border of the app card**—creating a studio-grade 3D foreground/background separation instead of a boxy circular webcam bubble!
  - Anchor the speaker's torso all the way to `y = 1920` (no floating cut-off shoulders).

---

## 3. Pacing & Sound Restraint

- **Jump-Cut Polish:** Cut mistakes, restarts and filler words (`cut_fillers`); keep natural beats and reactions (default `pacing: natural`). A subtle `1.00x` -> `1.10x` punch-in on real topic pivots only (a few per minute) prevents visual fatigue.
- **Foley-Matched Audio:**
  - App card slide-in: `assets/sfx/swoosh_transition.mp3` (`0.26`)
  - Behind-head display text lock: `assets/sfx/papercut_thump.wav` or `assets/sfx/boom_impact_real.mp3` (`0.34`, sparingly)
  - Real UI tap / cursor click inside app card: `assets/sfx/pop_real.mp3` or `assets/sfx/typing_click.mp3` (`0.26`)
  - Music bed: `assets/music/lofi_founder_beat.mp3` or `tech_minimal_bed.mp3` ducked cleanly to `0.10–0.12`. Master `-14 LUFS`.

---

## 4. Guardrails & Safe Zones (`qa_guardrails`)

- Keep captions and app cards clear of TikTok/Reels chrome: `top >= 12%`, `bottom <= 78%`, `right <= 86%` on lower half.
- Verify `subject_matte` edges around hair/head on a contact sheet before final render; if a matte edge flickers, feather `1px` or swap that beat to a clean full-bleed punch-in.
- Run `qa_guardrails` to confirm zero caption clipping, safe CPS, and clean audio loudness.
