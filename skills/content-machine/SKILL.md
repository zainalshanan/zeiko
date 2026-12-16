---
name: content-machine
category: strategy-memory
formats: ["9:16", "16:9", "4:5", "pdf"]
best_for: End-to-end content strategy, niche idea generation, workspace memory management (brand.json, NOTES.md, blacklist.md), and PR-to-Video or Product Launch intake
---

# Content Machine (Brand Memory, Self-Learning Rulebook & Launch Intake)

Cutroom's persistent creative brain and pre-production workflow. Keeps every video, carousel, and thumbnail aligned with the creator's identity, learns permanently from every piece of feedback, eliminates AI-sounding copy, and turns raw code PRs, changelogs, or product builds into publish-ready multi-format campaigns.

---

## 1. Workspace Memory Files (Always Read First!)

Before writing a single script, storyboard, carousel, or thumbnail, read all three workspace memory files at the Cutroom root:

1. **`brand.json`** — Visual & voice source of truth:
   - `brand_name`, `handle`, `website`, `niche`, `cta`
   - `primary_color`, `accent_color`, `bg_color`, `heading_font`, `body_font`, `default_tone`
   - Always inject these exact tokens into HyperFrames scenes, carousels, thumbnails, and closing CTAs unless a specific client repo overrides them (e.g., `apple-product-demo` extracting a client's site tokens).
2. **`NOTES.md`** — Self-learning creative rulebook:
   - Holds concrete preferences, aesthetic rules, pacing lessons, and privacy constraints learned across past edits.
   - **Self-Learning Protocol:** Whenever the user corrects a choice (e.g., *"never use glitch transitions on client demos"*, *"keep hook under 2.5s"*, *"always anonymize client revenue numbers"*), append a crisp, dated bullet to `NOTES.md` so Cutroom never repeats the mistake.
3. **`blacklist.md`** — Banned AI-cringe phrases & clichés:
   - Before finalizing any script, voiceover (`tts_kokoro`), caption, or carousel slide, scan the text against `blacklist.md` and rewrite every flagged phrase into sharp, concrete human language.

---

## 2. Niche Idea Research & Hook Matrix

When the user asks for content ideas or a weekly content batch:

1. Anchor ideas in `brand.json`'s `niche` and `default_tone` across **4 proven content pillars**:
   - **Build / Proof:** Real client ships, live demos, before/after metrics, speed-runs (`apple-product-demo`, `screenshare-longform`).
   - **Breakdown / Contrarian:** Teardowns, architecture insights, industry myths (`papercut-collage`, `canvas-minimal`, `documentary-v1`).
   - **Quick Tactical Win:** 30–45s actionable tip or mini-workflow (`persa-shorts`, `amethyst-faceless`).
   - **Saveable Reference:** Frameworks, checklists, tear-down decks (`carousel-deck`).
2. For each chosen idea, write **3 distinct opening hooks** (<= 12 words, spoken in `<= 2.5s`):
   - *Result-First Hook:* Lead with the finished visual outcome.
   - *Contrarian Hook:* Challenge an assumption the audience currently holds.
   - *Process / Tension Hook:* Drop straight into the hardest moment of the build.

---

## 3. PR-to-Video & Product Launch Intake

Turn a GitHub PR, commit diff, changelog, or local project repo into a full multi-asset launch kit in one structured intake:

1. **Extract Real Evidence (Zero Made-Up UI):**
   - Inspect the PR diff, `README.md`, routes, CSS/Tailwind tokens, and screenshots/logos directly from the repository.
   - Identify the **1 hero user benefit** (what changed for a real human, not just internal refactors) and **2–3 concrete visual proof beats**.
2. **Route To Cutroom Style Packs:**
   - **Hero Launch Demo (9:16 or 16:9):** Pair `apple-product-demo` (for UI/device polish) or `screenshare-longform` (for deep technical walkthroughs) with real brand tokens + `tts_kokoro` (if faceless) or recorded founder voice.
   - **Social Teardown Carousel (4:5 / LinkedIn PDF):** Distill the architecture or before/after wins into a 6–8 slide `carousel-deck` via `render_slides`.
   - **Packaging:** Generate a 4-variant `thumbnail-cover` grid via `render_slides` so the launch ships with tested packaging.
3. **Privacy & Honesty Check:**
   - Never expose real customer emails, phone numbers, API keys, or unauthorized private client revenue metrics. Replace sensitive figures with clearly sanitized demo data or approved anonymized metrics per `NOTES.md`.

---

## 4. Handoff To Production

Once the angle, hook, style pack, audio mode, and output formats are locked:
- Hand the structured beat sheet (Hook -> Proof Beats -> Payoff -> CTA) straight into Cutroom's batch plan (`cutroom_execute`) with exact skill pack rules and QA checks enabled.
- After delivery, log any notable user feedback or winning pattern back into `NOTES.md`.
