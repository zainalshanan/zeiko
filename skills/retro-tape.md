---
name: retro-tape
category: style
formats: ["9:16", "16:9", "4:5"]
best_for: Camcorder nostalgia for music, fashion, food, travel, events and "how it started" stories
---

# Retro Tape

Looks like someone found the tape. Warm, imperfect, close to people. It works because it feels personal, so the footage has to be real moments rather than posed ones.

## Fixed
- **Colour:** `color_grade: "faded"` (or `film` for a cleaner version). Compare on skin with `preview_frames`.
- **Tape wear:** the `vhs` effect in short bursts of 0.5 to 1.5 seconds at cuts and memories. Running it through the whole video makes it unwatchable.
- **Light:** `light-leak` between chapters, twice at most in a minute.
- **Pace:** `energy: "calm"` or `standard`. Hold shots longer than feels normal, then cut on a movement.
- **Type:** small, plain, rarely. A date or a place, in the corner, and gone.
- **Captions:** `minimal-clean`, or none when nobody speaks.

## Make this one different
Pick a year and a reason for the camera to be there: a wedding guest in 1996, a skate shop in 2003, a cook filming for their sister. That decides the frame (4:3 inside 9:16, or full), the lettering, the music and how shaky it is. Two tapes from different years should not look alike.

## Sound
Room sound matters more than music. Keep voices and clatter, put a low bed under them (`music_volume` about 0.12), and let one section play with no music at all. `glitch_cut` once, on the biggest jump in time.

## Skip
- Fake REC dots and battery icons, unless the story is about the camera.
- `glitch` and `rgb-split`: that is broken digital, not tape.
- Sharp 60 fps footage. Leave it at 24, 25 or 30.
