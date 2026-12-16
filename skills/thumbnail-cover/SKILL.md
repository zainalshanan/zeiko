---
name: thumbnail-cover
category: thumbnail-design
formats: ["16:9", "9:16"]
best_for: High-CTR 4-variant YouTube thumbnails (1280x720) and Instagram/TikTok Reel Covers (1080x1920) with a side-by-side comparison grid rendered via render_slides
---

# Thumbnail & Cover Generator (4-Variant Comparison Grid)

A disciplined, high-CTR packaging workflow that generates **4 genuinely distinct thumbnail/cover concepts** locally via Cutroom's `render_slides` (plus optional `subject_matte` speaker cut-outs), outputting full-resolution variants AND a `2x2` side-by-side comparison sheet so the creator can pick the winner at real feed scale.

---

## 1. Output Specifications

| Target | Resolution | Safe-Zone Rules |
| :--- | :--- | :--- |
| YouTube Thumbnail (`16:9`) | `1280 x 720` PNG (`< 2 MB`) | Keep bottom-right `210 x 72px` completely clear of text/faces (YouTube duration badge overlay) |
| Reel / Short Cover (`9:16`) | `1080 x 1920` PNG | Keep **ALL** core face & title inside the center `1080 x 1080` square (`y: 420..1500`) so it crops cleanly on the 1:1/4:5 profile grid! |

---

## 2. The 4-Variant Strategy (Never 4 Minor Color Tweaks!)

Always deliver **4 genuinely different creative angles** so the creator can compare psychology, hierarchy, and visual punch side by side:

1. **Variant A — Bold Curiosity / Subject Cutout:**
   - Expressive speaker frame isolated via `subject_matte` with crisp subtle rim light, paired with **2–4 giant words** (`115–150px`, high contrast) and 1 visual prop/metric.
2. **Variant B — Visual Proof / Before-After Split:**
   - Clean 2-panel comparison (`OLD` muted/desaturated vs. `NEW` crisp/vibrant) with a bold dividing arrow or dramatic metric jump (`0 -> 42 bookings`).
3. **Variant C — Minimal Apple / Product Hero:**
   - Ultra-clean dark or studio-paper backdrop with a sleek 3D device/UI focal shot (real product screen or metric card) and a razor-sharp 2–3 word editorial headline. Zero clutter.
4. **Variant D — Editorial / Pattern-Interrupt Poster:**
   - High-contrast color-blocked or archival collage composition (e.g. bold red/paper or violet/glass contrast) built to break feed blindness against neighboring videos.

---

## 3. High-CTR Composition Rules

- **The 3-Element Ceiling:** Maximum **3 focal elements** per thumbnail (e.g., 1 Subject/Object + 1 Short Headline + 1 Visual Proof Badge). More than 3 elements destroys instant comprehension.
- **The 4-Word Ceiling:** Never repeat the video title word-for-word. Use `1–4` punchy, complementary words that create an open curiosity gap (e.g., Title: *"How I Built an AI Video Editor in Rust"* -> Thumbnail: `"ZERO TIMELINES."`).
- **Squint & Feed-Size Test:** Every variant must remain instantly readable when shrunk to `320 x 180` (mobile YouTube feed width). Use thick, clean display typography (`Anton`, `Inter Black`, `Archivo Black`), strong figure-ground separation, and `>= 7:1` headline contrast.
- **No Clickbait Lies & No AI Slop:** Never fake distorted hands/faces, avoid garish oversaturated yellow/red glow spam unless brand-appropriate, and respect `NOTES.md` and `blacklist.md`.

---

## 4. Cutroom Execution (`subject_matte` + `render_slides`)

1. **Frame Extraction:** If cutting from an existing video, grab crisp candidate frames via `shot_sheets` (choosing open eyes, sharp focus, expressive reaction, clean lighting).
2. **Optional Cutout (`subject_matte`):** Run `subject_matte` on the chosen hero frame to separate subject cleanly from background, enabling clean drop shadows, rim glows, and depth-layered text behind the shoulders.
3. **Render All 4 + 2x2 Comparison Grid (`render_slides`):**
   - Output `thumb_A.png`, `thumb_B.png`, `thumb_C.png`, `thumb_D.png` at native resolution (`1280x720` or `1080x1920`).
   - Render `thumb_grid_2x2.png` showing all 4 variants labeled `A`, `B`, `C`, `D` both at full grid size and at simulated mobile feed thumbnail scale (`320px` wide) for immediate side-by-side picking.
4. **Inspect Before Delivering:** Visually check `thumb_grid_2x2.png` for clipped text, YouTube timestamp collisions, messy matte hair edges, or weak contrast, and fix any weak variant immediately.
