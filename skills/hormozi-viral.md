---
name: hormozi-viral
category: style+script
best_for: Fast-paced TikTok, Reels, and Shorts maximizing 3-second hold rate and value density
---

# Alex Hormozi Viral Style Skill

## 1. Script Structure (30–55 seconds)
Never open with "Hey guys" or self-introductions. Open *in media res* with friction.

1. **The Counter-Intuitive Hook (0–3s):**
   - Formula: *"Most [audience] stay broke/stuck because they still [common habit]."* or *"Stop doing [X] if you want [desired outcome]."*
   - Agency Example: *"Your local business is losing 30% of its bookings because you make customers call you."*
2. **The Proof / Pain Agitation (3–15s):**
   - Formula: State the concrete reality with numbers or a vivid 1-sentence story.
   - Agency Example: *"My own barber was running two shops on pen and paper. I hate calling people—so I built him an entire website and booking system."*
3. **The Value Mechanism / Payoff (15–40s):**
   - Formula: Break the solution into 2–3 rapid, concrete steps (no fluff, every sentence advances the story).
   - Agency Example: *"Step 1: Live custom site. Step 2: Automated SMS reminders. Step 3: iPads synced across both shops. Bookings exploded and no-shows vanished."*
4. **The High-Value Takeaway / Soft CTA (40–50s):**
   - Formula: Leave them with a punchy truth + zero-desperation CTA (*"Link in bio if you want this built."*).

## 2. Cutroom Editing Recipe
- **Pacing / Rough Cut:** Ruthless dead-air removal (`trim_silences_ms: 350`). Cut EVERY breath, stutter, retake, and filler word in `words.json`.
- **Captions:** `caption_style: "hormozi-pop"` (ALL-CAPS heavy bold, 2–3 words max, bright yellow popping active word, auto-fit safe margins).
- **Color Grade:** `color_grade: "vibrant"` (bright, punchy contrast so yellow/white captions snap off the background). Optional: keep it only if skin and walls look better than ungraded in `preview_frames`; indoor or phone footage usually does not need it.
- **Camera Movement:** Alternate punch-in zooms (`1.12x–1.18x`) every 3–5 seconds (`zoom_keyframes.json`) or `whip-zoom` / `punch-cut` on emphasis words so the frame never feels static.
- **Visual Interrupts (Every 3–6s):**
  - Short `1.2s–2.5s` transparent HTML overlays (`scenes/<id>/index.html`, `1080x1920`, `background: transparent`) showing bold stat counters, red `✕` callouts, or tweet/SMS cards.
  - Fast `split-top` or `fullscreen` live website B-roll cutaways (`j_cut_ms: 200`).
- **Effects (`effects`):**
  - `whip-zoom` on the hook (`0–2s`) and major topic pivots
  - `bw-punch` + `shake` on rejection/failure beats
  - `flash` (`120ms`) entering proof reveals
- **Sound Design (`sfx_cues` & `music_file`):**
  - Clean, restrained SFX: `swoosh_transition`, `pop_real`, `boom_impact_real`, `bell_ding` (volume `0.35–0.55`).
  - Optional subtle `lofi_founder_beat.mp3` at `music_volume: 0.11` (auto-ducked under voice).
