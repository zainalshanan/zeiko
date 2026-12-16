---
name: papercut-collage
category: kinetic-collage
formats: ["9:16", "16:9"]
best_for: High-energy talking-head clips, podcast highlights, editorial commentary, and punchy idea breakdowns with kinetic graph-paper collage motion
---

# Papercut Collage (Graph-Paper & Dark-Grid Kinetic Style)

A dense, print-editorial kinetic collage style built for Cutroom (`hyperframes` + `html-gsap`). The speaker sits in a clean 16:9 composition (delivered full-frame for `16:9` or centered as a `1080x608` horizontal band at `y=656` on a matte black `9:16` reel—never awkwardly center-cropped). Every ~1.2 seconds, the edit cuts away to tactile off-white graph-paper cards or dark grid cards packed with archival imagery, one-word-at-a-time speech-locked typography, and synthesized percussion SFX.

---

## 1. Visual Design Tokens

| Token | Value | Usage |
| :--- | :--- | :--- |
| Paper Ground | `#F3F1EA` with `24px` faint `#D8D4C8` graph grid | Primary editorial cutaway cards (~39% of runtime) |
| Dark Grid Ground | `#0E0F12` with `28px` subtle `#23262E` grid | High-contrast emphasis cards & portals (~14% of runtime) |
| Accent Red | `#D22836` | Strictly **one** accent keyword, ring, or rule per card |
| Primary Ink | `#141414` (on paper) / `#F5F4F0` (on dark) | Display words, guides, timestamps |
| Typography | `Helvetica Neue` / `Inter` Medium (display), `Barlow Condensed` (`assets/fonts/BarlowCondensed-600.woff2`), `Patrick Hand` (`assets/fonts/PatrickHand.woff2`) | Main pop words (~13% band height), metadata guides, handwritten photo notes |

---

## 2. Cutroom Pipeline & Workflow

1. **Voice & Word Timings First:** Extract word-level timestamps (`words.json`) before building cards. Anchor every word pop, sticker land, and card swap to exact `word_id` onsets.
2. **Speaker Framing & Grade:**
   - Reframe talking footage into two static angles (wide ~87% crop, close ~69% crop) with the speaker positioned on the right half so the left 45% holds left-aligned words and paper stickers.
   - Keep speaker exposure bright and clean (`contrast=1.04`, `saturation=1.06`, slight warm balance). **Never** darken, vignette, or slow-push on speaker shots; use static punch-ins and brief 2–3 frame impact shakes instead.
3. **Archival Imagery via `fetch_wikimedia`:**
   - Call `fetch_wikimedia` sequentially (1 request at a time to avoid Wikimedia rate limits) to pull public-domain/CC archival prints for every key noun or metaphor.
   - Convert prints to high-contrast grainy black-and-white (`multiply` blend on paper cards); reserve full color for **at most one** color collage moment and one center hero print.
   - Always record CC BY / BY-SA attributions into `IMAGE_CREDITS.md` in the project directory.
   - Never place the speaker's face on cutaway cards.
4. **HyperFrames Kinetic Vocabulary:**
   - **Word Pops & Flickers:** Words snap in on the spoken onset (`POP` overshoot). Hero keywords use a 2-frame bar wipe -> grey -> `#D22836` red sweep -> white flicker.
   - **Stepped Pixel Portal:** Tall rect -> cross -> 5 cells -> 11-cell stepped circle cycling archival frames every 2 frames, ringed in `#D22836`.
   - **Dealt Prints & Film Strips:** Rotated prints flying in (`DEAL`), Muybridge-style sprocket sequences with timecode, zoom-through nested frames with speed lines, and `Patrick Hand` handwritten annotations orbiting a center photo.
   - **Speaker Overlays:** Paper stickers landing beside left-side captions, measurement guide hairlines (`W/H`, `X/Y`, `BASELINE`), and frame-slice strip slams on major transition words.
   - **Grid Outro:** Snap all collected archival prints into a rapid contact grid (1 frame per cell) and slam the closing `#D22836` keyword on top.

---

## 3. Sound Design (`assets/sfx/papercut_*.wav`)

Papercut runs **SFX-driven by default** (no music bed unless explicitly requested; if added, duck to `-11.5 dB` under voice and drop out completely under quiet dark cards). Target `-14 LUFS`, `-1 dBTP`.

| Visual Beat | Asset | Notes |
| :--- | :--- | :--- |
| Frame 0 hard opening | `assets/sfx/papercut_drop.wav` | Start directly on the edit—no monitor/timeline hook |
| Spoken word pops (3 of 4 words) | `papercut_pop_1.wav` .. `papercut_pop_5.wav` | Alternate pitches so consecutive words feel organic |
| Bar reveals, stickers, landing prints | `papercut_click_1.wav` .. `papercut_click_4.wav` | Lower gain (`0.25–0.35`) on rapid dealt piles & portals |
| Cut to graph-paper card | `papercut_thump.wav` | Crisp low-mid hit |
| Cut back to speaker | `papercut_whoosh_boom.wav` | Clean momentum reset |
| Card changes & major beats | `papercut_boom_1.wav` .. `papercut_boom_3.wav` | Tight sub-boom punctuation |
| Stepped portal open | `papercut_mask_hit.wav` | Sync to frame 1 of mask expansion |
| Red accent word / highlight | `papercut_ding.wav` | Use sparingly for key callouts |
| Flickers, slices, typing guides | `papercut_glitch.wav`, `papercut_bleeps.wav` | Keep short and crisp |

---

## 4. Guardrails & QA

- **Zero dead frames:** Every card must already hold its opening grid + first moving element on frame 0 of the cut.
- **Cutaway rhythm:** ~48% speaker, ~39% paper cards, ~14% dark grid cards; never hold on the speaker longer than 3.0 seconds without a cutaway, sticker, or punch-in.
- **Forbidden:** Bottom-center subtitle boxes, heavy strokes, cross-dissolves, white flash transitions, or risers (`papercut_prerise.wav` / `papercut_riser_drop.wav` are legacy—do not use).
- Run `qa_guardrails` and inspect 2 frames before and after every cut to ensure no sticker bleeds past its shot boundary.
