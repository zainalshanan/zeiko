---
name: iman-gadzhi-cinematic
category: style+script
best_for: Moody, high-authority mini-documentary Reels, Shorts, and YouTube explainers
---

# Iman Gadzhi Dark Documentary Style Skill

## 1. Script Structure (45–75 seconds)
Reads like a high-stakes narrative expose—serious, confident, rhythmic pauses, street-smart authority.

1. **The Agitation Hook (0–3s):**
   - Formula: *"What if I told you that [positive/normal action] is actually keeping you trapped?"* or *"It has never been easier to outpace traditional businesses than right now."*
   - Agency Example: *"Most small businesses think having an Instagram page is enough. It's quietly costing them six figures a year."*
2. **The Context, Villain & Credibility (3–20s):**
   - Formula: *"The old way wants you to [slow manual grind]. Take it from me—[street-smart proof]."*
   - Agency Example: *"They tell you to answer every DM by hand. Take it from me—I've spent 4 years building AI and custom software. Two salon sisters were drowning in Instagram DMs, missing hundreds of bookings every month."*
3. **The "Unique Mechanism" Protocol (20–50s):**
   - Formula: Introduce your solution as a named **System** or **Protocol**, never a "tip".
   - Agency Example: *"You don't need to hire 3 more staff. You need the Zero-Friction Booking Protocol: custom multi-service logic, automated deposits, SMS reminders, and an AI receptionist that drafts every reply in seconds."*
4. **The High-Authority Close (50–65s):**
   - Formula: *"The businesses that install this in 2026 win their market. The rest stay stuck on pen and paper. Link in bio."*

## 2. Cutroom Editing Recipe
- **Aesthetic & Color Grade:** `color_grade: "moody"` (rich dark contrast, subtle desaturation, luxury documentary vibe). Compare with ungraded in `preview_frames`; skip it if the footage is already dark or faces lose detail.
- **Texture & Cinematography (`effects`):**
  - Full-clip subtle `film-grain` (`at_ms: 0, duration_ms: 90000`) + `vignette` (`at_ms: 0, duration_ms: 90000`) to remove sterile webcam flatness!
  - `rgb-split` (`160ms`) + `shake` (`220ms`) on major reveals or villain lines.
  - `blur-focus` behind floating dark-glass Apple Notes, KPI counters, or minimalist timeline graphics so the overlay pops with 3D depth!
  - Optional `letterbox` during the opening 0–3s hook for instant Netflix-doc gravitas.
- **Captions:** `caption_style: "minimal-clean"` or `"box-pill"` (refined, understated, never loud cartoon yellow—let the dark visuals carry luxury authority).
- **Bespoke Motion Graphics (`write_overlay_scene`):**
  - Build sleek dark-glass **Apple Notes**, **Revenue/Booking Counter Graphs**, **iMessage/DM Notification Cards**, or **System Architecture Diagrams** (`#0B0E14`, subtle `#10B981` or warm gold `#D4AF37` accents, smooth GSAP/cubic-bezier easing).
- **Pacing:** Slightly more breathing room than Hormozi (`trim_silences_ms: 600`) so dramatic pauses land with weight.
- **Sound Design (50% of the vibe!):**
  - Layer `tension_riser` before the protocol reveal, `boom_impact_real` on thesis drops, `typing_click` during Apple Notes / code overlays, `message_pop` on DM beats, `whoosh_real` on transitions.
  - Background bed: `tech_minimal_bed.mp3` at `music_volume: 0.16` (auto-ducked seamlessly under voice).
