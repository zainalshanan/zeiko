---
name: viral-hooks
category: script
best_for: Writing, scoring and testing the first three seconds of a short video, including hooks found inside existing footage
---

# Viral Hooks

The first line and the first frame decide whether the rest gets watched. Write many, score them, show the user the best three.

## 1. Find the raw material first
A hook is a true, specific thing said early. Before writing, collect from the script, transcript or notes:
- the most surprising number or result
- the mistake, loss or argument
- the moment something visibly changes
- what the viewer believes that is wrong

With footage already recorded, look for the hook **inside it**: read the transcript for the strongest sentence, wherever it is. Moving a line from 0:41 to the front usually beats writing a new one. To move it, rebuild the A-roll with `join_takes` (`files: [{ file, start_ms, end_ms }, ...]`, best line first), then `transcribe` the result.

## 2. Hook shapes
Fill these with the user's facts. They are shapes, not lines to paste: a viewer has heard the stock versions.

| Shape | How it works | Example |
|---|---|---|
| **Result first** | Show the ending, then how | "This took my barber from 30 no-shows a month to 2." |
| **Costly mistake** | A loss the viewer could also be having | "I paid for ads for a year with the wrong button on my page." |
| **Contradiction** | Disagree with something they do | "Posting every day is why you're not growing." |
| **Open story** | Start in the middle of the trouble | "He looked at the app I built him and said no." |
| **Name the viewer** | They know it is for them | "If you cut hair on your own, stop taking bookings by text." |
| **Visible test** | A question the picture will answer | "Can a free phone app beat a $2,000 camera?" |
| **Specific list** | A number and a payoff, not "tips" | "Three settings that make your phone footage look expensive." |
| **Overheard** | Someone else's words | "My client asked why I charge for something ChatGPT does." |
| **Time or price** | An unlikely limit | "I had four hours and no budget." |
| **Proof on screen** | Say little, show the thing | (dashboard climbing) "This is one post." |
| **Confession** | Honest, slightly uncomfortable | "I almost shut this down in March." |
| **Object** | Hold up the thing the video is about | "This $9 part is why your videos sound bad." |

## 3. Score each one
0 to 2 for each. Be strict: most first drafts score 5 or 6.

| | 0 | 1 | 2 |
|---|---|---|---|
| **Specific** | Could open any video | One concrete detail | Only this video could open this way |
| **Gap** | Nothing left to learn | Mild curiosity | I need the answer |
| **For whom** | Everyone | Implied | They know in one second |
| **Said aloud** | Reads like writing | Fine | Sounds like a person, 12 words or fewer |
| **First frame** | Someone about to talk | Related picture | The picture makes the point with the sound off |

**8 to 10:** use it. **6 or 7:** fix the lowest row. **Below 6:** drop it.

Then two gates that are not negotiable:
- **True.** The video must prove it. No invented numbers, no "secret", no promise the video does not keep.
- **Paid off.** Note the time where the hook is answered. If you can't, it is bait.

The score sorts your own ideas. It is not a prediction of views, so never present it to the user as one.

## 4. Build the first three seconds
- Speech starts within 0.3s. Cut the breath, the "so", the "hey guys" and any logo.
- Something moves in the first half second: a push in, a cut, an object, the result itself.
- The words on screen are the claim in 3 to 6 words, not a transcript of it. Design it for this video.
- Change the picture by about 2.5s.
- Read the first frame alone, small, with no sound. Would you stop?

Check with `preview_frames { times_ms: [0, 500, 1000, 1500, 2500, 3000] }`.

## 5. Hand over
Save to `hooks.md`: the top three with scores, which shape each uses, the first frame, and where it pays off. Say which one you would use and why.

**Testing hooks:** render the best two or three as separate files (`output_name: "hook-a"`), identical after the opening. The user posts both and keeps the shape that wins. Write the winner in `NOTES.md` if they share the result.
