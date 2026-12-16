---
name: carousel-deck
category: static-carousel
formats: ["4:5", "9:16", "pdf"]
best_for: High-save Instagram 4:5 (1080x1350), LinkedIn multi-page PDF/PNG carousels, and TikTok Photo-Mode 9:16 (1080x1920) swipe decks rendered locally via render_slides
---

# Carousel Deck (IG 4:5, LinkedIn PDF/PNG & TikTok Photo Mode)

A crisp, local HTML/CSS -> high-DPI PNG & PDF carousel workflow powered by Cutroom's `render_slides` tool. Designed for high saves, shares, and swipe-through rate across Instagram (`1080x1350`), LinkedIn (`1080x1350` PNGs bundled into a multi-page PDF), and TikTok Photo Mode (`1080x1920`).

---

## 1. Supported Output Formats & Safe Zones

| Platform | Dimensions | Output Files | Safe Margins |
| :--- | :--- | :--- | :--- |
| Instagram Carousel (4:5) | `1080 x 1350` | `slide_01.png` .. `slide_08.png` | `84px` all sides; avoid bottom-right corner (`80px`) for tag badge |
| LinkedIn Document Carousel | `1080 x 1350` | `slide_01.png`.. + `carousel.pdf` | `84px` all sides; leave bottom `70px` clear of LinkedIn PDF scrubber |
| TikTok Photo Mode (9:16) | `1080 x 1920` | `slide_01.png` .. `slide_08.png` | Top `220px`, bottom `400px`, right `150px` clear of TikTok UI overlays |

---

## 2. Proven 6–8 Slide Narrative Architecture

1. **Slide 1 — The Scroll-Stopping Hook:**
   - One sharp, curiosity-driven headline (`6–10 words max`, `78–96px` display type).
   - Supporting visual anchor (clean UI card, before/after comparison, bold stat, or editorial cutout) + subtle `"Swipe ->"` cue.
   - Pull palette, fonts, and `@handle` directly from `brand.json`.
2. **Slides 2–6 (or 7) — High-Signal Value Slides:**
   - **Strict One-Idea-Per-Slide Rule:** Max `25–40 words` per slide. If a point needs 80 words, split it into two slides.
   - Use scannable visual rhythm: slide number pill (`02 / 07`), punchy bold subhead (`48–56px`), 1 crisp diagram / code card / mini-chart / versus table / 2–3 short bullet lines (`30–34px` body copy).
   - Create visual continuity across swipe boundaries (consistent header/footer baseline, subtle progress bar, or an arrow/graphic bleeding off the right edge onto the next slide).
3. **Final Slide — Clear Save & Action CTA:**
   - Recap the core takeaway in 1 punchy line.
   - Single clear CTA from `brand.json` (`cta`, `website`, `@handle`) — e.g., *"Save this for your next launch"* or *"Comment 'TEMPLATE' for the link"*.

---

## 3. Copy & Visual Craft Standards

- **Respect `blacklist.md`:** Zero AI-cringe clichés (*"delve"*, *"game-changer"*, *"unlock the power of"*, *"in today's fast-paced world"*). Write in crisp, direct human voice matching `brand.json`'s `default_tone` and `NOTES.md`.
- **Visual Restraint:** Generous whitespace (`>= 30%` open canvas). Maximum 2 font families (`heading_font` + `body_font`), 1 primary ink, 1 muted secondary ink, and 1 accent color.
- **Real Proof > Stock Fluff:** Embed real product screenshots, real code snippets, or clean vector charts rather than generic stock illustrations.

---

## 4. Local Rendering & QA (`render_slides`)

1. Author each slide as clean, self-contained HTML/CSS with exact fixed viewport (`1080x1350` or `1080x1920`), embedded local fonts (`assets/fonts/` or system/brand fonts), and `box-sizing: border-box; overflow: hidden`.
2. Render all slides locally at crisp 1:1 / 2x pixel density via `render_slides` (generating numbered PNGs plus a combined PDF when targeting LinkedIn, and a multi-up overview sheet for rapid visual review).
3. **Mandatory Visual QA Pass:** Open and inspect the rendered overview sheet and individual slides:
   - **Contrast Check:** Body text `>= 4.5:1` WCAG contrast against background; headlines `>= 7:1`.
   - **Zero Clipping:** No text truncated by `overflow: hidden`, no orphan 1-word dangling lines on headlines, no overlapping badges or footers.
   - **Phone Readability:** Verify all body copy is `>= 28px` (at 1080px width) so it reads effortlessly on a mobile screen without pinching to zoom.
