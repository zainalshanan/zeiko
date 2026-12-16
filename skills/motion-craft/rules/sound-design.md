# 3-Layer Sound Design & Audio-Reactive Rules (`motion-craft/rules/sound-design`)

Pro editors (Johnny Harris, Vox, cinema trailers) treat audio as **three distinct layers**, not just "voice + loud music + spammed whooshes."

## The 3-Layer Sound Stack
1. **Layer 1 — Speech / Narrative Anchor (Voice-Led Projects):**
   - Measure voice stem first with `check_timeline` (or `ffmpeg -af volumedetect`). Bring quiet mic recordings up cleanly rather than crushing everything to one blind preset.
2. **Layer 2 — Atmospheric Bed / Score:**
   - Use either an atmospheric drone/tension pad (`synth_sfx` → `drone-dark` / `drone-warm`) or genre-appropriate BGM ducked `16–22 dB` underneath speech.
   - In **music-led montages/hype reels**, let music drive energy, drops, and full dynamic contrast!
3. **Layer 3 — Restrained Micro-Foley & Transitions (`synth_sfx` / `earshot`):**
   - Call **`synth_sfx`** to synthesize clean, local, zero-API-key foley & film accents (uses **`earshot`**'s 922-sound library automatically if installed, with a built-in procedural fallback for `drone-dark`, `drone-warm`, `riser-tension`, `sub-drop`, `micro-click`, `paper-rustle`, `soft-whoosh`, `data-blip`, `shutter`, `typewriter`).
   - **Zero Spam:** Cap explainers at **3–6 intentional cues per minute**, synced within `±0.15s` of a real visible motion event, and blended subtly (`volume: 0.14–0.32`) below speech.

## Audio-Reactive Visuals (`audio_envelope`)
Call **`audio_envelope`** (`{ input: "raw/voice.wav", fps: 30 }`) to generate `assets/audio_envelope.json`, then sample it inside any HTML/Canvas/3D scene via `CutroomMotion.sampleEnvelope(env, frame)` so waveforms, highlights, glows, and beat cuts react mathematically to speech emphasis and bass hits.
