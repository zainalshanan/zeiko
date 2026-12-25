---
name: saas-founder-proof
category: style+script
best_for: Showing real websites, apps, AI automations, and desktop demos (Screen Studio + Ali Abdaal style)
---

# SaaS & Agency Founder Proof Style Skill

## 1. Script Structure (40–60 seconds)
Friendly, crisp, "show don't tell" builder energy—proof on screen by second 10.

1. **The Relatable Frustration Hook (0–4s):**
   - Formula: *"I got so tired of [annoying real-world problem] that I just coded the fix myself."*
2. **The Twist / Conflict (4–18s):**
   - Show the obstacle (rejected first pitch, complex double-booking logic, chaotic Instagram DMs) so there is real narrative tension.
3. **The Live Proof Walkthrough (18–42s):**
   - Show the actual live website or desktop app (`capture_url` or desktop recording) in **`split-top`** or **`pip-corner`** layout so viewers see BOTH the working product AND your facial reactions!
   - For full 16:9 desktop recordings, use **Screen Studio smooth camera pan/zoom follow** (`set_zooms` with adjacent labeled keyframes like `0-3s (0.28, 0.35, 1.75x)` -> `3-6s (0.72, 0.55, 1.85x)`) to glide smoothly across the exact UI buttons you are explaining!
4. **The Measurable Result + Clean CTA (42–55s):**
   - Concrete business outcome + clean brand card (`yourbusiness.com · Link in bio`).

## 2. Cutroom Editing Recipe
- **Pacing:** Tight conversational rhythm (`trim_silences_ms: 500`).
- **Captions:** `caption_style: "karaoke-read"` or `"box-pill"` (super legible, modern tech aesthetic).
- **Color Grade:** none by default; `"cinematic"` or `"warm"` only if clearly better than ungraded in `preview_frames`.
- **B-Roll Proof:** `layout: "split-top"` (website/app top 54%, face bottom 46%) or `"pip-corner"`, with `j_cut_ms: 220` and `l_cut_ms: 150`.
- **SFX & Music:** `camera_shutter_real` into proof reveals, `message_pop` for notifications, `swoosh_transition` for UI cards, `bell_ding` on results, `lofi_founder_beat.mp3` at `music_volume: 0.14`.
