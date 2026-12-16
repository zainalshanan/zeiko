---
name: apple-product-demo
category: motion-design+storyboard
best_for: Apple Keynote / Linear / Stripe style UI product demos, 3D device showcases, and clean storytelling with restrained pro sound design
---

# Apple Keynote Product Demo & Motion Restraint Skill

Use this skill whenever showcasing a website, app, booking flow, SaaS dashboard, or client build—or whenever the user asks for sleek, modern, high-craft motion design instead of noisy CapCut templates.

---

## 1. Storyboard-First Protocol (Before Writing Code)
Never spam random overlays or effects on every sentence. Design a **deliberate 4–6 beat visual storyboard** first:
- **Beat Budget:** 1 hero motion centerpiece (e.g., 5–8s 3D iPhone booking walkthrough + Apple SMS reminder) + max 3–5 clean typographic/UI callouts across a 60–90s video.
- **Visual Hierarchy:** Every frame has ONE clear focal point. Generous negative space (`>= 20%` breathing room). Zero overlapping clutter.

---

## 2. Real Brand & Repo Asset Extraction (Never Fake Generic UI!)
When the user provides a client repo (e.g., `acme-website`) or live URL:
1. Read `src/styles/globals.css` / `tailwind.config.*` to extract **exact brand hex tokens & font families** (e.g., a brand with warm paper `#F5F4F2`, near-black `#111111`, `#FFFFFF` cards, `#E3E1DD` hairlines, `Archivo` + `Inter`).
2. Copy real logos (`public/*logo*.png|svg`) and real team/product photos (`public/team/*`) into `<project>/assets/brand/` and embed them via relative paths (`../../assets/brand/...`) in your motion scenes.
3. Read the real route/component (e.g. `src/routes/book.tsx`) so the animated UI faithfully shows the **real product steps** (e.g. Location → Service & Barber → Time Slot → Confirmed → Automated Apple SMS Reminder), NOT generic placeholder rectangles!

---

## 3. Apple Keynote Motion Physics & 3D Device Choreography
- **Spring Physics (NEVER linear):**
  - Use critically/lightly damped spring curves (`spring(t, stiffness=180, damping=22)` or `cubic-bezier(0.16, 1, 0.3, 1)`).
  - Stagger child UI cards by `50–80ms` (`2–3` frames at 30fps) so lists cascade effortlessly.
- **3D Hardware Mockup (iPhone 16 Pro / MacBook Pro):**
  - Wrap the real brand UI inside a dark titanium bezel (`border-radius: 58px`, subtle `1.5px` titanium edge highlight, Dynamic Island pill, soft layered studio shadow `0 50px 100px rgba(0,0,0,0.55)`).
  - Animate a gentle continuous 3D camera drift (`perspective(1400px) rotateY(-7deg → +4deg) rotateX(4deg → 1deg)`) + subtle specular glass sheen sweeping diagonally across the glass.
  - Show a translucent **tactile finger-tap cursor** (`34px` frosted ring + expanding press ripple) moving smoothly with ease-in-out between real buttons, pressing (`scale(0.95)`), and triggering silky horizontal slide transitions between steps.
- **Apple iOS SMS Reminder Banner:**
  - Dim/soft-blur the background screen slightly (`filter: blur(3px) brightness(0.85)`) as a native frosted-white/dark iOS notification banner (`border-radius: 26px`, green Messages icon, sender name in bold, `"now"`, crisp 2-line reminder text) drops with spring physics right below the Dynamic Island!

---

## 4. Strict Visual FX & Sound Design Restraint (ANTI-SLOP RULES!)
Amateur AI edits fail by putting 15 effects and 15 mismatched sounds everywhere. Follow strict cinema restraint:

### Visual FX Rules
- **MAX 3–5 timed visual FX per minute** (e.g., 1 subtle `bw-punch` ONLY on the emotional turning point like a rejection, 1–2 subtle `flash` or clean zoom pushes).
- **FORBIDDEN in sleek/Apple/business edits unless explicitly requested:** `rgb-split`, `glitch_cut`, rapid `shake` spam, `cash_register` cartoon sound, or stacking more than 2 `whip-zoom` passes (too many rescale passes also bloat FFmpeg render time!).
- Keep camera zoom punch-ins gentle (`1.08×–1.15×`, smooth `ease-in-out`) — never jarring jump-scares.

### Sound Design Matching Rules
Every single sound MUST match a real visual cause on screen (foley realism):
| Visual Event | Exact Matching SFX | Volume |
| :--- | :--- | :--- |
| UI button tap inside iPhone demo | `pop_real` (soft) or `typing_click` (short) | `0.25–0.32` |
| Apple SMS / iMessage banner drops down | `message_pop` or `imessage_ding_real` | `0.50–0.60` |
| Phone / B-roll smoothly slides in | `swoosh_transition` (short, airy) | `0.28–0.35` |
| Emotional rejection / hard pause | `boom_impact_real` (ONLY ONCE per video!) | `0.42` |
| Subtle background bed | `lofi_founder_beat.mp3` or `tech_minimal_bed.mp3` | `0.10–0.13` |

If a sound doesn't have an exact matching visual motion on screen, **leave it silent** — silence + crisp voice beats noisy SFX spam every time.
