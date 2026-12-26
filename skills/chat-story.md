---
name: chat-story
category: faceless
formats: ["9:16"]
best_for: Stories told through a text conversation, with or without a narrator (client messages, awkward replies, customer support, dating, family)
---

# Chat Story

A conversation unfolds on screen and the viewer reads along. No camera needed. The tension is in the wait before each reply.

## Shape (25 to 50 seconds)
1. **Open on the message that causes the trouble.** No title card, no "wait for it".
2. **Four to nine messages**, each one short enough to read once. Cut every message that doesn't change something.
3. **One long pause** before the reply that matters: typing dots, silence, nothing else moving.
4. **End on the last message**, or one spoken line about what happened. Not both.

## Look
- One conversation, large, in the middle of the frame. Text at least 44 px at 1080 wide. Keep the sender names consistent.
- Messages arrive one at a time and push older ones up. Never show the whole chat at once.
- Behind it: quiet footage, a colour or a texture that suits the story. It should not compete.
- `graphic { kind: "chat" }` is quick for a short exchange inside another video. When the chat **is** the video, build the scene (`write_overlay_scene`): scrolling history, typing dots, read receipts, a missed call, a photo arriving.
- Don't copy a real app's logo or exact screen. An invented messenger reads just as well.

## Make this one different
Decide these from the story, not from habit: the messenger's colours and shape, light or dark, the background, the time of day in the status bar, and the one unusual thing that happens (a message deleted, a name changing, a voice note, a wrong recipient).

## Sound
- A soft pop per message (`message_pop`), quieter than the voice. Drop it for the message that matters.
- Two voices from `tts_kokoro` if it is read aloud, or no voice and a low bed.
- Captions off when the messages are already the text (`burn_subtitles: false`).

## Honesty
Invented chats are fiction: don't present one as a real client, testimonial or news. Real chats need names, numbers and faces removed, and the user's word that they may share it.
