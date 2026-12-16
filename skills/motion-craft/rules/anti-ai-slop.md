# Anti-AI-Slop & Directing Taste Rules (`motion-craft/rules/anti-ai-slop`)

Distilled from *Impeccable*, *video-director*, and top motion studios. Load before designing any scene.

## Hard Ban List (Never Output These)
1. **Boxes-of-Words Slides:** Never turn a narration into 4–6 identical rounded rectangles with numbered labels (`01 Thumb Tap -> 02 Radio Waves`). Illustrate the *actual physical objects or mechanisms*.
2. **Neon Purple-Blue AI Slop:** Avoid generic dark-indigo backgrounds with neon magenta/cyan drop-shadows, floating random bokeh dots, or glowing rainbow borders unless the brand explicitly demands cyberpunk.
3. **Robotic Linear Motion & Dead Stops:** Never use linear easing for entrances or stop every element dead between poses. Use `CutroomMotion.spring()`, `easeOutExpo`, or continuous `CutroomMotion.flow()`.
4. **Simultaneous Pop-In:** Never reveal 5 items on the same frame. Stagger hero -> supporting -> labels by `70–110ms`.
5. **Default Generic Centered Text Walls:** Use asymmetric editorial grids, clear visual hierarchy (1 hero focal point per beat), generous breathing room, and intentional typography pairings (serif display + clean geometric sans + mono for telemetry/numbers).
6. **Fake Drawn UI When Real Exists:** Never hand-draw a crude fake screenshot of an app/website. Use `capture_url`, real screenshots, `fetch_icon`, or `fetch_stock` / `fetch_wikimedia`.

## Per-Film Directing Dials (Decide Before Building)
- **Clock:** `voice-led` (record/measure VO word timings first) vs `music-led` (`beat_detect` grid first — score decides the arc) vs `designed` (silent/product loop).
- **Continuity:** `carry-through` (hero shape morphs across cuts) vs `editorial-cut` (varied shot sizes + J/L cuts) vs `camera-plane` (one continuous infinite canvas).
- **Text Policy:** `visual-first` (2–5 word accents max; illustration carries 80% of meaning) vs `kinetic-type` (when the user explicitly wants bold typography-led ads/reels).

## Look Proof Gate (Save Time & Tokens)
Before building 10+ scenes, render **2–3 `preview_scene` stills** of your most *different* beats (e.g., wide opening + macro mechanism + data/map beat) to verify palette, contrast, typography, and `layout_warnings: []` before committing to the full render.
