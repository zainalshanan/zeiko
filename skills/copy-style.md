---
name: copy-style
category: workflow
best_for: Matching the style of a video the user links or uploads ("make mine like this TikTok"), then saving that look for next time
---

# Copy a Style From a Link

Copy how the video is made, never what it says or shows. The user's footage, words, brand and claims stay their own.

## 1. Get it
`fetch_reference { url, name? }` works for TikTok, Reels, Shorts, YouTube and most other video pages. It saves the video in `raw/`, tags it `reference` (it can never be cut into the edit) and returns:
- `opening_sheet`: the first seconds, frame by frame
- `contact_sheet`: the whole video
- `REFERENCE.md`: cut times, average shot length, sound levels
- `transcript`: the words, when someone speaks

If the site asks for a sign-in, tell the user in one line: they can save the video themselves and drop it in, or send a different link. Don't try to work around it. For an uploaded file, tag it `reference` and run `analyze_reference`.

A long video: pass `max_sec`, or ask which part they like.

## 2. Read it like an editor
Open both sheets, then pull full-size frames at the moments that matter (`ffmpeg -ss`). Write `style_notes.md` with what you **saw**, each line backed by a time:

| | Write down |
|---|---|
| **Hook** | What is on screen in the first second. What makes you stay: a question, a result, a face, movement? |
| **Pace** | Average shot length, where it speeds up, how long the longest hold is |
| **Framing** | How close the face is, headroom, zooms: hard cut or slow push? |
| **Captions** | Words at a time, height on screen, weight, case, colour, highlight, how they arrive |
| **Graphics** | What they show, how often, how they enter and leave, type and colour |
| **Colour** | Contrast, warmth, saturation, grain |
| **Sound** | Music or none, how loud under the voice, which moments get an effect |
| **Shape** | Hook, build, payoff, ending, with times |

Then name the **three things that make it work**. Those must survive. The rest can bend to fit the user's footage.

## 3. Turn it into an edit
- Set `energy`, `pacing`, `caption_style`, `caption_y` and `color_grade` to the nearest match, and check against the reference with `preview_frames` side by side.
- Nearest isn't close enough? Build it: custom captions as an overlay scene, a `.cube` look, an ffmpeg filter, hand-written HTML. Do not settle for a preset that misses one of the three things.
- Draw the graphics from scratch in the reference's language (its spacing, weight, movement), with the user's colours and subject. Don't trace its logos, characters or artwork.
- Match rhythm to the user's own words, not the reference's timestamps. A 40-second script does not need the reference's 23 cuts.
- Missing ingredients (no B-roll, one camera angle)? Say so and use the closest honest substitute.

## 4. Check, then offer to keep it
Put a frame of yours next to a frame of theirs at the hook, the middle and the end. Fix what differs in kind, not in detail.

In the summary: what you matched, what you changed on purpose, and what you could not match.

If the user likes it, save it as a style of its own: `skills/<their-name>.md` in the Zeiko folder with `name`, `category: style`, `best_for` and the notes as instructions. It then shows up with the other styles.

## Leave alone
- The reference's footage, voice and music. A trending sound has to be added in the app where it is licensed.
- Its script. Same structure is fine, same sentences are not.
- Any person's face or voice.
