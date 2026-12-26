---
name: noir-interview
category: style
formats: ["16:9", "9:16"]
best_for: Serious interviews, founder stories, confessions and profiles in black and white with one accent colour
---

# Noir Interview

Black and white, long looks, few words on screen. The viewer should feel that nobody is selling anything.

## Fixed
- **Colour:** `color_grade: "noir"`. One accent colour for the whole film, from the brand or an object in the story, used on type only and no more than three times.
- **Pace:** `energy: "calm"`, `pacing: "natural"`. Keep the pause before a hard answer; it is the best shot you have.
- **Camera:** slow pushes (1.00 to 1.08 over 6 to 10 seconds) on the lines that matter. No whips, no punch-ins.
- **Captions:** `editorial-thin` or `editorial-sub`, white, low, no highlight.
- **Finish:** a light `vignette`. `film-grain` only if the footage is very clean.

## Make this one different
Start from the person. Their work gives you the inserts (hands, tools, the empty shop), their words give you the chapter titles, and their object gives you the accent colour. Choose one typeface with a character that fits them; do not reach for the same serif each time.

## Shape
1. **Cold open:** the most honest sentence in the interview, face only.
2. **Who and where** in one line of type, after they have earned attention.
3. **Two or three chapters**, each turning on a decision. Cover jumps with inserts, not zooms.
4. **The hard question**, with the silence left in.
5. **End on a look or an action**, not a slogan.

## Sound
Clean the voice first (`enhance_video { task: "clean_audio" }` if the room is noisy). Sparse music that stops for the hard question. No effects on type.

## Watch for
Dark skin and dark clothes can sink into a dark background in black and white. Check every setup with `preview_frames` and lift the shadows on that clip instead of the whole film.
