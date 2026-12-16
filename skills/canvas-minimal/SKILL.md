---
name: canvas-minimal
category: editorial-explainer
formats: ["16:9", "9:16"]
best_for: Thought-leadership explainers, strategy breakdowns, founder essays, and educational videos blending fine-art editorial calm with clean blue-line vector diagrams
---

# Canvas Minimal (Editorial Paintings & Blue-Line Explainers)

A restrained, intellectual editorial video style supporting both **16:9 YouTube** (`1920x1080`) and **9:16 Vertical** (`1080x1920`). Built around warm gallery paper, classical/editorial artwork pulled via `fetch_wikimedia`, self-drawing cobalt blue-line diagrams, and calm creator presence (~30–35% face on screen). Every on-screen visual device earns its own subtle foley sound—nothing gratuitous.

---

## 1. Visual Design Tokens

| Token | Value | Usage |
| :--- | :--- | :--- |
| Warm Canvas Paper | `#F7F5EF` with subtle `2%` fine paper grain | Primary explainer canvas & card backdrop |
| Ink Charcoal | `#18191D` | Primary headlines, axis labels, body copy |
| Editorial Blue | `#1D4ED8` (vivid) / `#2563EB` (strokes) | Self-drawing flow arrows, underline callouts, active chart series |
| Muted Slate | `#64748B` | Secondary annotations, grid ticks, citations |
| Card Hairline | `#E2DFD5` (`1.5px`) | Versus cards, structured matrices, museum picture frames |
| Typography | `Georgia` / `Playfair Display` (editorial titles), `Inter` (diagram labels & UI), `JetBrains Mono` (numbers/stats) | Generous whitespace (`>= 25%` breathing room) |

---

## 2. Structural Pacing & Screen Ratio

- **30–35% Face-Time Rule:** Open on the speaker (or an immediate visual hook card -> speaker within 3 seconds), then spend 65–70% of the runtime on visual teaching canvases, editorial paintings, and diagrams while the voice carries the narrative smoothly across cuts.
- **Dual-Format Layout Discipline:**
  - **16:9:** Horizontal flow diagrams (left-to-right arrows), side-by-side versus cards, and museum-matted editorial paintings with right-hand caption annotations.
  - **9:16:** Vertical top-to-bottom causal chains, stacked versus cards, and centered matted artwork inside the safe middle `60%` band (`y: 260..1460`). Never shrink a 16:9 diagram down to unreadable micro-text—reflow nodes natively for vertical.

---

## 3. Core Visual Devices (HyperFrames / `html-gsap`)

1. **Self-Drawing Blue-Line Flow Arrows:** SVG paths animated via `stroke-dashoffset` with smooth `power2.inOut` easing (`0.45s–0.7s`), connecting crisp rounded concept pills or minimal hand-drawn icons.
2. **Versus Cards (`A vs B`):** Clean two-column (16:9) or two-row (9:16) hairline cards comparing old vs. new paradigms. Dim the losing side (`opacity: 0.45`) and highlight the winning side with a `#1D4ED8` border and check mark.
3. **Animated Stat & Curve Charts:** Single-insight line curves, compounding hockey-sticks, or 3–4 bar comparisons that draw on sync'd to spoken numbers. Label data directly on the bar/point—avoid cluttered legends.
4. **Editorial Paintings & Archival Plates (`fetch_wikimedia`):**
   - Pull public-domain classical paintings, architectural sketches, or historical engravings via `fetch_wikimedia` to illustrate abstract human concepts (focus, leverage, patience, craft).
   - Frame artwork inside a clean museum mat with a `1px` border and slow Ken Burns drift (`1.00x -> 1.05x`), plus optional subtle blue-line callout brackets pointing to a detail in the painting.
   - Save attributions in `IMAGE_CREDITS.md`.

---

## 4. Device-Emitted Sound Design

Every visual device emits **its own quiet, physically plausible SFX**—never blast generic risers or cinematic booms:

| Visual Device | Matching SFX | Gain |
| :--- | :--- | :--- |
| Blue-line arrow or chart curve drawing on | Soft airy pen/swoosh (`assets/sfx/swoosh_transition.mp3` trimmed short) | `0.18–0.24` |
| Diagram node / pill popping into place | `assets/sfx/pop_real.mp3` or `assets/sfx/papercut_pop_2.wav` | `0.22–0.28` |
| Versus card flip / stat milestone tick | `assets/sfx/typing_click.mp3` or `assets/sfx/papercut_click_2.wav` | `0.24–0.30` |
| Positive insight / highlighted takeaway | `assets/sfx/ding_success.wav` or `assets/sfx/bell_ding.mp3` (sparingly) | `0.28` |
| Background bed | `assets/music/lofi_founder_beat.mp3` (warm, unobtrusive) | `0.09–0.12` |

---

## 5. Guardrails & QA

- **One idea per canvas:** Clear the previous diagram before drawing a new concept, or pan smoothly across an infinite canvas (`translateX/Y`) so the viewer tracks spatial relationships.
- **Legibility Check:** No diagram label smaller than `28px` at 1080p. Verify contrast and layout spacing with `qa_guardrails` and inspect keyframe stills at each diagram's peak state.
- **Anti-Slop:** Zero glitch effects, zero neon glows, zero rapid shake spam, and zero meme GIF clutter.
