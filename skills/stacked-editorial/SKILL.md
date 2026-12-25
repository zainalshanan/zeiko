---
name: stacked-editorial
category: talking-head-short
formats: ["9:16"]
best_for: Clean, premium 9:16 creator/real-estate/lifestyle Reels — thin one-word captions, stacked lead-in + hero-word type cards in mixed fonts with soft colour gradients, hero words tucked behind the speaker's head, blur-in / motion-blur entrances, cinematic drone & B-roll cutaways
---

# Stacked Editorial (Thin Captions + Stacked Hero Type + Depth)

A clean, expensive-looking 9:16 (`1080x1920`, 30fps) talking-head style. Nothing shouts: no boxes, no outlines, no emoji, no bouncing.
The rhythm is two layers that alternate:

1. **Thin captions** — one small, thin white word at a time at chest height (native caption preset `editorial-thin`).
2. **Stacked type cards** — on the 1–2 key phrases per sentence, a small lead-in line (`I'm not`, `but the`, `if you're`) stacks tight against a **big hero word** (`AI.`, `location`, `Instagram`), often **behind the speaker's head**. Cards are rendered by the native `stack_type` op.

Everything enters with a soft **blur-in** (or a horizontal **motion-blur slide**) and exits by blurring out. That softness is the signature.

---

## 1. Design tokens

| Token | Value | Use |
| :--- | :--- | :--- |
| Thin caption | `caption_style: "editorial-thin"` — Inter Display Light, ~54px @1080, white, faint blurred halo, y ≈ 0.70 (chest). Set `caption_y` at least 0.06 below the chin (`chin_y` from `check_eyeline`), never on the mouth | Every spoken word outside a card |
| Lead-in line | `light` / `thin` 56–80px, white, or `serif` 80–110px | First words of the phrase |
| Hero word | 150–230px: `black` (Inter Display Black, -0.045em), `geo` (Poppins ExtraBold), `serif` / `serif-italic` (Instrument Serif), `black-italic` | The one word that matters |
| Hero colour | White, or ONE soft gradient: gold `#F6C453→#E08A2E`, blue `#2563EB→#22D3EE`, orange `#FB923C→#F59E0B`, violet `#B49CFB→#7C3AED`, magenta `#F472B6→#D946EF`, olive `#A3A635→#6B7A1E` | Pick 1–2 accents per video and reuse them |
| Stack spacing | Lines overlap slightly (`gap` default `-0.1` × size; `-0.18` for serif pairs) | Lead-in "kisses" the hero word |
| Shadow | Very soft drop shadow (built in); never strokes | Legibility on bright skies |

Font pairings that match the references:
- **Thin + Black** (`light`/`thin` lead-in + `black` hero): "but the / **location**", "I'm not / **AI.**"
- **Condensed serif** (`serif` caps + `serif` or `serif-italic`): "AND THIS / IS IT.", "Every, / *neighborhood*"
- **Geo + gradient** (`light` lead-in + `geo` gradient hero): "if you're / **videographer**", "STOP / SCROLLING"
- **Italic luxe** (`light-italic` lead-in + `black-italic` gradient hero): "I put these 2 / ***luxury***"

---

## 2. Workflow

1. Choose takes on picture and sound: run `review_takes` first, prefer the ones where the speaker faces the camera, and leave out moments where they are reading or checking notes (keep deliberate turns between clips). Several takes or locations? `join_takes` them into one `raw/aroll.mp4` first and `transcribe` that. Then `list_project_state` (read `edit_budget`), then `cut_fillers` for clean jump cuts: cut mistakes, restarts and ums, but keep the beat after a punchline (default `pacing: natural`). Jump cuts already refresh the frame; add a `1.08x`–`1.12x` punch-in (`set_zooms`) only on the 2–4 lines per minute that deserve emphasis, never on every sentence.
2. Pick **card moments**: the hook (first 1.5 s) gets one, then about one every 3–6 s on the punchline word of a phrase. A card spans the whole phrase (lead-in word start → ~250 ms after the hero word ends), usually 1.4–3 s.
3. Save the edit plan **without** the cards first (`caption_style: "editorial-thin"`, no `color_grade`: keep the footage as shot. Only for flat, dull exteriors try `warm` or `vibrant`, and keep it only if `preview_frames` with and without it is clearly better; never grade indoor or phone talking heads unless asked). The `stack_type` op needs `edit_plan.json` saved so it can cut the speaker matte from the same edit.
4. Run `stack_type` with all cards in one call:

```json
{ "op": "stack_type", "args": {
  "scene_id": "hook",
  "cards": [
    { "start_ms": 120, "end_ms": 1900, "y": 0.2, "behind_subject": true,
      "lines": [
        { "text": "I'm not", "font": "thin", "size": 96, "enter": "letters" },
        { "text": "AI.", "font": "black", "size": 230, "gradient": ["#F6C453", "#E08A2E"], "enter": "rise", "delay_ms": 260 }
      ] },
    { "start_ms": 2400, "end_ms": 4300, "y": 0.17,
      "lines": [
        { "text": "but the", "font": "light", "size": 64 },
        { "text": "location", "font": "black", "size": 170, "enter": "rise", "delay_ms": 120 }
      ] },
    { "start_ms": 9000, "end_ms": 11200, "y": 0.42,
      "lines": [
        { "text": "the more I", "font": "serif", "size": 96, "enter": "track" },
        { "text": "show up", "font": "serif-italic", "size": 190, "gradient": ["#B49CFB", "#7C3AED"], "enter": "slide-left", "delay_ms": 120, "gap": -0.18 }
      ] }
  ] } }
```

5. `render_composite`. `stack_type` writes its overlays (each text overlay before its matte) and caption suppress ranges straight into `edit_plan.json`, replacing cards it made earlier under the same `scene_id` prefix. Re-run it with the same prefix to revise cards; use a new prefix to add more, or `replaces: ["old_prefix"]` to swap a set out. (`apply: false` returns them instead.)
6. Self-QA on `qa/contact_*.png` and spot frames at each card: hero word readable, head tucked over only the **bottom edge** of a behind-subject word with every letter readable, no double text with thin captions.

### Card fields (`stack_type`)
- Card: `start_ms`, `end_ms`, `y` (0–1, block centre; heads are usually 0.25–0.38 in a medium shot), `x` (default 0.5), `align` (`center`/`left`/`right`), `behind_subject`, `exit` (`blur` default / `fade` / `none`), `exit_ms` (default 260).
- Line: `text`, `font` (`thin`, `light`, `light-italic`, `medium`, `semibold`, `black`, `black-italic`, `serif`, `serif-italic`, `geo`, `geo-semibold`), `size` (px at 1080 wide), `color` **or** `gradient` + `gradient_angle`, `tracking` (em), `upper`, `dx`/`dy` (px), `gap`, `enter`, `delay_ms`, `enter_ms` (default 420), `opacity`, `shadow`, `bleed` (let a huge word run off the frame edges on purpose, as in "*neighborhood*").
- `enter`: `blur` (default soft focus-in), `rise`, `drop`, `scale`, `track` (letter-spacing collapse), `letters` (per-letter blur stagger), `slide-left` / `slide-right` (horizontal motion blur), `none`.
- Op args: `matte_source` (optional — by default the op auto-renders a caption-free `matte_base` of the saved edit), `matte_model` (`u2net_human_seg` default and fast; `birefnet-portrait` for flyaway hair, ~40× slower), `force`.

### Behind-subject rules
- Use on about half the cards, where the hero word crosses the head or shoulders. The word must always read at a glance: it rests on top of the head, with the hair covering only the bottom quarter of the middle letters. Place `y` just above the head; `stack_type` measures the overlap and moves the card up if more is hidden (it reports `moved_up_to_y`, or a note when there is no room).
- The speaker needs to be reasonably still and well separated from the background. For walking shots or busy backgrounds, keep the card in front (`behind_subject: false`) and put it above the head.
- If anything in the edit before a card changes (cuts, zooms, framing), re-run `stack_type` so the matte matches again.

---

## 3. Cutaways, transitions & sound

- B-roll: drone push-ins, exterior hero shots, interior gimbal glides, details. 0.8–1.6 s each, `fullscreen`. Keep thin captions running over B-roll.
- Transitions: `whip-zoom` or `blur-focus` effects (180–260 ms) between locations; hard cuts within a location.
- Sound: soft `swoosh_transition` (0.18–0.24) on slide-in cards only, nothing on blur-ins. Music: warm, upbeat, minimal (`lofi_founder_beat` or a `fetch_sfx` music bed), ducked to ~0.12.

## 4. Guardrails
- At most one card on screen; never a card and a thin caption at the same time (suppression handles this).
- Hero word ≤ 92% of frame width unless `bleed` is deliberate; keep cards out of the top 9% and bottom 22% (Reels UI).
- One or two accent gradients for the whole video. White does most of the work.
- Run `qa_guardrails` before finishing.
