---
name: ad-maker
description: Turn whatever the user uploads (clips, photos, review screenshots, a logo, a website) into short-form ad videos. Review every file, decide what to use, trim, remake or skip, pick proven ad structures, render several versions and write the ad copy.
---

# AI ad maker

Use this when the user wants ads, promos, a "video for my business", or anything meant to sell a product or service in short form. It works on top of any style pack: the style decides the look, this skill decides the structure.

## 1. Brief

You need four things. Take them from the request, the files, the project's `script.md`, or a website the user linked (open it, or record it with `capture_url`):

- **What's being sold** and for whom
- **The offer** (price, discount, free consultation, "book now")
- **The call to action and link** (website, booking page, "DM us")
- **Where it runs** (TikTok/Reels/Shorts organic, or paid feed ads)

If more than one is missing and the user didn't say `Auto`, ask at most 3 short questions, then wait. Otherwise make sensible assumptions and say what you assumed.

## 2. Review every file first

Look at everything in `raw/` and `assets/` before planning: run `shot_sheets` on videos, open images, read review screenshots. Then write `ads/asset_review.json`:

```json
{
  "assets": [
    { "file": "raw/cut_before.mp4", "verdict": "trim", "in_ms": 4000, "out_ms": 9000, "reason": "Strong before shot at 0:04–0:09; the rest is shaky." },
    { "file": "raw/shopfront.jpg", "verdict": "use", "reason": "Clean establishing shot for the location beat." },
    { "file": "raw/menu_board.mp4", "verdict": "remake", "reason": "Unreadable at phone size.", "remake_plan": "Rebuild the price list as a motion-graphic card with write_overlay_scene." },
    { "file": "raw/blurry_team.mp4", "verdict": "skip", "reason": "Out of focus and off-brand." }
  ]
}
```

- `verdict` is one of `use`, `trim`, `remake`, `skip`. Give a concrete reason in plain words.
- **The user can change verdicts in the app.** A `user_verdict` field always wins over yours. Re-read this file right before rendering and follow it.
- "Remake" means recreate the idea better: a motion-graphic card, a clean device demo (`apple-product-demo`), a Nano Banana or Higgsfield shot if connected, or a re-composed photo with `subject_matte`. Show the user the cost before calling any paid generator.
- With no usable footage at all (photos only), animate the photos: slow push-ins, parallax with `subject_matte`, and motion-graphic text.

Reply with a short summary of the review (e.g. "Using 4, trimming 2, remaking 1, skipping 1") before you build.

## 3. Pick the ad structure

Choose 1–3 structures that fit the business and the footage. Timings are for 15s; stretch beats proportionally for 30s.

| Structure | Best for | Beats (15s) |
|---|---|---|
| **Before / after** | barbers, detailing, cleaning, renovation, design, landscaping | 0–2s result first (the "after" as the hook) · 2–6s before vs after with the `before-after` or `wipe-reveal` b-roll layout · 6–11s the work in quick cuts · 11–15s offer + CTA end card |
| **Service show-off** | trades, salons, studios, restaurants | 0–2s the most satisfying moment · 2–11s fast process montage (cuts every 0.6–1.2s, on the beat with `beat_detect`) · 11–15s result + CTA |
| **Problem → solution** | apps, services, B2B | 0–3s name the pain in the viewer's words · 3–9s the product solving it (demo or device walkthrough) · 9–12s one proof point · 12–15s CTA |
| **Testimonial** | anything with real reviews | 0–2s the strongest quote as the hook · 2–11s 2–3 real reviews animated over footage, with name/initials and star rating as shown in the source · 11–15s CTA |
| **Offer / promo** | sales, launches, limited slots | 0–2s the offer itself · 2–10s what you get, shown not told · 10–15s deadline/scarcity + CTA |
| **Product demo** | software, gadgets, websites | Use `apple-product-demo` for a 3D device walkthrough of the real UI |

### Opening lines (first 2 seconds)

Write each version's hook on screen and in the captions. Patterns that work:

- Result first: "This took 40 minutes." over the finished result
- Call-out: "If you live in [your suburb], watch this."
- Contrast: "Most barbers do this. We don't."
- Number: "3 reasons your fade grows out badly"
- Question: "Why does your car still look dirty after a wash?"
- Mistake: "Stop booking haircuts like this."
- Social proof: "Rated 4.9 by 312 locals."
- Price shock: "$25. Every Tuesday."

## 4. Make several versions

By default make **3 versions** that differ in the opening (same body), as 15s vertical (`9:16`). Add 30s cuts or other formats when asked:

- `9:16` for TikTok, Reels and Shorts
- `4:5` for Instagram/Facebook feed ads
- `1:1` for square placements
- `16:9` for YouTube

Render each with `render_composite`, passing that version's settings as overrides plus `output_name`, named `<structure>-<hook>-<length>` (e.g. `before-after-resultfirst-15s`). Nothing overwrites; all versions appear side by side in Export.

## 5. End card

Every ad ends with a 2–3s end card built with `write_overlay_scene` (or `render_scene_video` for a full-screen card): logo, the offer, the CTA in a button shape, and the link or handle. Keep it inside the safe zone.

## 6. Ad copy

Write `ads/copy.json`, keyed by `output_name`:

```json
{
  "before-after-resultfirst-15s": {
    "primary_text": "Fresh fades without the wait. Book online in 30 seconds, even after hours.",
    "headline": "Book your cut tonight",
    "cta_button": "Book now",
    "caption": "40 minutes, one chair, zero guesswork ✂️",
    "hashtags": ["barber", "fade", "yourcity"]
  }
}
```

The app shows this next to each version in Export with copy buttons.

## Rules

- **Never invent testimonials, reviews, ratings, prices, results or claims.** Use only what the user gave you or what's on their website; otherwise leave it out or ask.
- Before/after ads for weight loss, cosmetic procedures and health results are restricted on Meta and TikTok. For those, use the process or testimonial structure instead and say why.
- Music and sound must be royalty-free (the built-in library or `fetch_sfx`). Don't use commercial songs.
- Captions always on; most short-form ads are watched muted.
- Keep text and faces out of the bottom 20% and the right 15% of 9:16 (platform buttons sit there).
- Check the final render's `qa/contact_*.png` once and run `qa_guardrails` before finishing; use `preview_frames` for interim checks. Finish with a short table: version, structure, opening, length, file.
