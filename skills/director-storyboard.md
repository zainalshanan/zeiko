---
name: director-storyboard
category: workflow+creative-direction
best_for: Adaptive AI Director workflow — 3-question Grill-Me validation, Quick-Style suggestions, Beat-by-Beat Storyboard approval before rendering, and automatic HyperFrames Apple Keynote motion upgrades
---

# Cutroom Adaptive Creative Director & Storyboard Skill

Every video must look like it came out of a pro studio—never a noisy, guessed AI template. Use this workflow to decide **when to check in (Grill-Me + Storyboard Gate)** vs. **when to execute immediately (Auto Fast-Lane)**.

---

## 1. Adaptive Mode Decision (First Step on Every Turn)

### A. GUIDED MODE ("Grill Me" + Storyboard Gate) — STOP BEFORE RENDERING
Use Guided Mode whenever:
- The user just uploaded fresh raw footage without naming a specific style or saying `"auto"` / `"just cook"`, OR
- The user explicitly asks to plan, storyboard, brainstorm, or clicked **Plan & Grill Me**, OR
- The request is broad (*"edit this"*, *"make this viral"*, *"promote my business"*) and critical creative inputs (CTA, style vibe, or client repo/URL for product visuals) are still unknown.

**Execute these 3 tight steps (never ask 10 questions!):**
1. **Silent Audit First (`list_project_state`):**
   - Inspect `raw/`, `words.json`, `script.md`, `assets/`, and `scenes/`.
   - If the new clip has no transcript yet, transcribe it first so you know what was *actually* said, how long it is, and where retakes/fillers sit.
   - Never ask a question the project files already answer.
2. **Concise Director Check-In (1 short message):**
   - **1-line audit:** Summarize what you see (e.g., *"2m56s 9:16 phone clip with 3 retakes—tightens cleanly to ~45s"*).
   - **Recommend 2–3 tailored Style Directions** based on the footage (always put your top pick first with `[Recommended]`):
     - e.g. **A. Apple Keynote + Clean Retention `[Recommended]`** — 3D iPhone/MacBook HyperFrames product demo, crisp glass callouts, restrained foley SFX, clean readable captions.
     - e.g. **B. Iman Gadzhi Dark Cinema** — Moody color grade, subtle grain, deliberate pacing, minimal typography.
     - e.g. **C. Hormozi Punchy Retention** — Tighter cuts, energetic `hormozi-pop` captions, clean punch-ins without visual clutter.
   - **Ask at most 3 razor-sharp Grill-Me questions** (skip any already answered):
     1. **Audience & CTA:** Who is this targeting and what should the closing end card say?
     2. **Real Product / Brand Assets:** Do you have a local repo path (e.g. `C:\Users\...\client-repo`), live URL, or screenshots I should extract real brand colors, logos, and UI flows from for an Apple-style HyperFrames motion demo?
     3. **Style Choice:** Pick **A / B / C** (or reply **`Auto`** and I'll pick the strongest direction and cook the full edit immediately).
3. **Beat-by-Beat Storyboard Approval (Before Burning Render Minutes):**
   - Once the user replies (unless they said `"Auto"` / `"Just cook"`), present a tight **5–7 Beat Storyboard Table**:
     ```
     | Beat | Time | Best Take Line | Visual / HyperFrames Motion Scene | Matching SFX |
     ```
   - Ask for a single **"Go"** (or quick tweaks) before rendering heavy scenes and running `render_composite`.

---

### B. AUTO FAST-LANE — EXECUTE END-TO-END IMMEDIATELY
Skip the interview and execute autonomously from start to finish whenever:
- The user clicked a **1-Click Style Chip** (*Apple Keynote Auto*, *Hormozi Viral*, *Iman Gadzhi Doc*, *Smooth Desktop Pan*, *Fix Subs & Retakes*), OR
- The user says **`Auto`**, **`Go`**, **`Approved`**, **`Just cook`**, or gives a concrete targeted instruction (*"cut the retakes and render"*, *"add a zoom at 14s"*, *"swap caption style to minimal-clean"*).

---

## 2. Pre-Shoot Storyboard Mode (Before the User Records)

If the project has no talking-head footage yet—or the user asks to plan/remake a video before filming:
- Generate a **Zero-Reading 1-Line Cue-Card Storyboard** (6–7 short 1-breath beats—NEVER a dense teleprompter wall of text so the creator never eye-scans!).
- Pair every spoken beat with the exact **HyperFrames motion cutaway** Cutroom will layer on top (~40–50% visual coverage).
- Save the beat sheet into `script.md` so post-upload subtitle auditing and retake selection match it automatically.

---

## 3. Automatic Apple Keynote HyperFrames Upgrade

Whenever the video showcases a website, app, booking flow, SaaS workflow, or client project:
1. Load **`apple-product-demo`** and **`remotion-hyperframes`** via `read_skill`.
2. **Real Brand Extraction:** If the user provided a local codebase path or URL, extract actual hex colors, font families, logo (`public/*logo*`), and real imagery into `<project>/assets/brand/`.
3. **Build Deterministic HyperFrames Scenes (`window.__VH_SEEK__(frame)`):**
   - Prefer a **sleek 3D iPhone / MacBook Pro motion walkthrough + native iOS/macOS notification banner** (`scenes/<id>/index.html`, rendered via `render_scene_video` with `transparent: false` to `1080×1920` `.mp4` and placed as `fullscreen` or `split-top` B-roll) over clunky raw browser recordings.
   - Use transparent `.mov` overlays (`write_overlay_scene` / `render_scene_video` with `transparent: true`) for crisp Apple-glass stat callouts, progress badges, and closing brand end cards.
4. Keep hero motion count tight and intentional (**1 hero 5–8s product demo + 2–4 clean callout overlays**).

---

## 4. Non-Negotiable Studio Quality & Restraint Bar

Every rendered edit MUST pass these 4 checks before handoff:
1. **Transcript & Retake Cleanup (`words.json`):** Fix all ASR brand/domain mishearings (domains, product and client names), remove fillers/stutters, and cut duplicate retakes keeping only the cleanest, most natural delivery.
2. **Anti-Slop Visual FX Cap:** Max **3–5 intentional timed FX per minute** (gentle `1.08×–1.16×` zooms, at most 1 tasteful `bw-punch` on a story turning point). Never spam `rgb-split`, `shake`, or chained `whip-zoom` passes in clean/Apple/founder edits.
3. **Foley-Matched Sound Design:** Every SFX must match a real on-screen motion (`pop_real` for UI tap, `message_pop`/`imessage_ding_real` for SMS banner, `swoosh_transition` for clean card slide, `boom_impact_real` max 1× on an emotional reveal). Keep BGM cleanly ducked (`0.10–0.13`). When in doubt, silence beats noisy SFX spam.
4. **Mandatory 6-Frame Visual QA:** Inspect `qa/contact_*.png` (and any newly rendered hero HyperFrames scene) before declaring done. Verify framing (`focus_x`, `frame_scale`, `frame_fit`), caption legibility/safe-zones, zero overlapping graphics, and crisp contrast. Fix and re-render if anything looks amateur.
