---
name: local-enhance
category: workflow
best_for: Upscaling to 1080p or 4K, 60 fps and slow motion, steadying shaky shots, removing grain and cleaning up voice, all on the user's own computer
---

# Local Enhancement

`enhance_video` runs on the user's computer: no upload, no fee. It can take a while, so use it when the footage needs it, not by habit.

## Always start with a check
```json
{ "op": "enhance_video", "args": { "task": "check" } }
```
It names the graphics card and says which tasks will run well. No suitable card: upscaling and frame smoothing are off, while steadying, denoising and voice cleanup still work. Tell the user what their computer can do rather than starting a job that will crawl.

## When to offer it
Look at the project first (`ffprobe` sizes and frame rates, listen, watch the shots):

| You see | Offer |
|---|---|
| Source under 1080p, or a tight crop that has gone soft | `upscale` before editing |
| They want 4K delivery | `upscale` the **finished** video |
| AI-generated clip that is small or soft | `upscale`, `look: "animation"` if it is drawn |
| Hiss, fan, traffic, room noise | `clean_audio` |
| Handheld shake that distracts | `stabilize` |
| Grainy night or indoor shot | `denoise` |
| A moment worth slowing down | `smooth` with `slow: 2` |
| Screen recording or gameplay at low frame rate | `smooth` |

Leave these alone: footage that already looks good, film grain or handheld movement that is part of the look, and 24/25/30 fps talking heads (60 fps makes them look like a video call).

If the user asked for it, do it. If you spotted it, fix cheap things (voice noise) as part of the edit and mention it; ask first for anything that takes more than a few minutes.

## Tasks
| `task` | Options | Notes |
|---|---|---|
| `upscale` | `to`: `1080p`, `1440p`, `4k` · `look`: `natural` (default), `detail`, `animation` | `natural` keeps skin real. `detail` is sharper and many times slower: short product or scenery shots only, never faces without comparing. `animation` is for drawn or flat graphics |
| `smooth` | none for 60 fps, or `slow`: `2` or `4` | Slow motion has no sound |
| `stabilize` | `strength`: `light`, `medium`, `strong` | Crops in slightly |
| `denoise` | `strength` | `strong` softens skin: compare first |
| `clean_audio` | `strength` | Start at `medium`. `strong` can thin a voice |

The original is never changed: the result is a new file next to it, with the same media tag. HDR footage is refused, because it would come out with wrong colours.

**Long jobs.** It times a few frames first and stops with an estimate if the job would pass `max_minutes` (15). Give the user that estimate, then use `accept_slow: true` if they agree. Shorter is better: enhance the seconds that end up in the video, not the whole recording.

## Where it goes in the edit
1. **Repairs first** (`clean_audio`, `stabilize`, `denoise`, small sources with `upscale`), before cuts and zooms.
2. To use the better A-roll, set `source_file` in `edit_plan.json` and in `zoom_keyframes.json` to the new file. Length and timing are the same, so `words.json` still fits. Slow motion is different: treat it as a new clip.
3. **4K last.** The compositor renders at 1080p, so upscaling the A-roll to 4K gains nothing. Render the final, then `{ "task": "upscale", "file": "renders/<final>.mp4", "to": "4k" }`.
4. Order for one clip: denoise, stabilize, upscale, then smooth.

## Check it
Compare one frame before and after at full size, on a face and on text. Waxy skin, invented texture or bent letters: go back to the original or a lighter setting. For voice, listen for a hollow or underwater sound. Tell the user what changed and how long it took. Upscaling sharpens what is there; it cannot recover a face or a number plate that was never recorded.
