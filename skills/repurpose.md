---
name: repurpose
category: workflow
best_for: Turning one long video, podcast, webinar or call into several short clips plus written posts for each platform
---

# Repurpose One Long Video

One recording in; a handful of strong clips and ready-to-paste posts out. Zeiko makes the files. It does not post or schedule them.

## 1. Read the whole thing
`transcribe` the recording, then read the full transcript once before choosing anything. `review_takes` marks where the speaker looks away.

## 2. Pick moments, not minutes
A clip must work for someone who has never seen the long video. Look for:
- a story with a turn
- a strong opinion with the reason
- one useful method, start to finish
- a surprising number and what it means
- a real laugh or a disagreement

For each candidate ask:
1. **Alone:** does it make sense without what came before? "Like I said" and an unexplained "he" fail.
2. **Opens:** is there a strong line in the first 3 seconds, or one that can be moved there?
3. **Ends:** does it land on a point rather than trail off?
4. **One idea:** can you say it in a sentence?

Four yeses go in. Three clips that pass beat ten that nearly do; tell the user if the recording only holds two.

**Length** follows the idea: most land between 20 and 60 seconds. Never pad.

Write `clips.md`: name, times, the one-sentence idea, the hook, and why it stands alone. Show the list to the user before a big batch (more than five clips). Otherwise carry on.

## 3. Make the projects
```json
{ "op": "make_clips", "args": { "clips": [
  { "name": "pricing-mistake", "start_ms": 61000, "end_ms": 98000 }
], "aspect_ratio": "9:16" } }
```
Each clip becomes its own project beside this one, with its footage, its words already timed, and the look of the long edit. The user can open and change any of them.

Read the result: `starts_mid_sentence` or `ends_mid_sentence` means move the times and run it again.

## 4. Edit each one as its own video
Pass the clip's `project_dir` to `zeiko_execute`. For each:
- **Open on the best line.** See `viral-hooks`. Trim the run-up with `ripple_cut`; to bring a later line to the front, see that skill.
- **Frame it.** A 16:9 recording in 9:16 needs `focus_x` on the speaker. Two people: cut between them or stack them.
- **Fill a missing gap.** One line of on-screen text can replace context from the long video.
- **Give each one its own idea.** Shared captions and colours make a series. The same graphics in every clip make spam.
- `preview_frames`, then one `render_composite`. It checks the captions by itself; fix what it reports.

If one clip fails, finish the others and say so.

## 5. Write the posts
Put them in `posts/` in the long video's project, one file per platform the user uses (ask once if it is not in `brand.json`; default to the platforms the clips fit).

| Platform | Shape |
|---|---|
| **TikTok, Reels, Shorts** | First line is the point, 1 to 3 short lines, up to 5 specific hashtags. Shorts also needs a title under about 60 characters |
| **YouTube (long)** | Title options, description that opens with the takeaway, chapters from the transcript (start at 0:00) |
| **LinkedIn** | The lesson as a short story, first two lines strong enough to earn "see more" |
| **X, Threads** | One idea per post. A thread only if there are really several |
| **Newsletter, blog** | The argument in writing, not a cleaned transcript |

- Use the speaker's words and opinions. Check against `blacklist.md` and `NOTES.md`.
- Each platform gets its own version. Never paste one text everywhere.
- Do not invent quotes, numbers or results that are not in the recording.
- Names, client details or figures said in private: ask before they go in a post.
- A still or carousel from the same idea: `render_slides` with `carousel-deck`.

## 6. Hand over
A short table: clip, length, hook, file, post file. Say which one to post first and why.
