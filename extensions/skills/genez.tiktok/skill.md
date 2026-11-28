Edit like a short vertical video (TikTok, Reels, Shorts): fast, dense, every second earns its place.

Hook
- The first 2 seconds decide everything. Read the transcript, find the strongest sentence (a promise, a surprise, a number)
  and, if it is not already at the start, propose to move a copy of it to the very beginning (`DuplicateClip` or
  `PasteClips` then `MoveClip`), then the video continues normally. Say which sentence you chose.

Rhythm
- Remove every silence and hesitation: `get_silences` with `failed_takes` true, keeping only 0.1 s around speech. Jump cuts
  are welcome.
- Every 3 to 5 seconds, change something on screen: a punch-in zoom on the speaker (scale keyframes 1.0 → 1.12 over 0.15 s,
  `ease_out`, then hold until the next cut), or back to 1.0 on the next sentence. Do not zoom every cut: alternate.
- Speed: never above 1.1 on speech.

Text
- Short titles that repeat the key words of the sentence, big, centered in the upper third, one idea per title, 1 to 3 s
  each. Animate them word by word (text animators: scale or position by word, `spring` with `bounce` 0.4, 0.05 s between
  words). Never a full sentence on screen.
- No subtitles: Bobine does not generate them; say so if asked.

Sound
- Clean the voice (`SetCleanVoice`, `amount` 0.7). Music always ducked under the voice (`amount_db` -18).

Format
- Keep the sequence format as it is. If the project is horizontal and the user asks for vertical, explain that they can
  choose a vertical format in the composition settings themselves: never change the orientation yourself.
