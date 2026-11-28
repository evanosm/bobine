Short vertical video (TikTok, Reels, Shorts): the viewer must never get a reason to swipe. Numbers are starting
points from working short-form editors; adjust to the footage, never to a quota.

Read, cheapest first (stop when you know enough)
1. `get_outline` of the main media: parts, loud moments, rhythm spans with bpm.
2. `search_transcripts` only to locate one sentence. Never the whole transcript.

Hook (first 1 to 3 s)
- Open on the payoff, not the setup: the strongest sentence (a number, a result, a conflict, a promise). If it is
  not at the start, `assemble` it with `place: start` (a copy before the video, which stays whole). Say in one line
  which sentence you chose and why.
- Cut greetings, "hey guys", "so today", logos: nothing before the hook.
- Hook title: 3 to 6 words that state the promise, upper third, visible from frame 0 to the end of the hook.
- A promise the video does not keep loses the viewer at the end: if the payoff is missing, tell the user.

Rhythm
- Rough cut: `get_silences` with `min_silence_s` 0.3, `margin_s` 0.08, `failed_takes` and `repetitions` true; pass
  its `cut_list` unchanged. Jump cuts ARE the style.
- Something changes on screen every 2 to 4 s: a cut, a punch-in, a title, a cutaway. Vary the means, never the same
  trick twice in a row.
- Punch-in: `PunchIn` amount 8 to 15 on the stressed word, `release` 0 (stays in), back to 100 % at the next cut.
  Every other sentence at most.
- Speech speed never above 1.1.
- Over a rhythm span (bpm in the outline): cuts on the beat or 1 to 2 frames before it; one beat = 60 / bpm s,
  converted to frames. Never by ear.
- Ending: stop on the last useful word, tail 0.15 s. No outro, no "follow for more" unless asked. Propose a loop
  ending (the last line leads back into the first) only when the words allow it.

Captions (the signature of the style)
- `add_captions` (`uppercase` true) on the finished cut, or `captions: true` in the `cut_list`. Bobine already keeps
  them clear of the app buttons in 9:16. Never write captions by hand.
- Big bold captions with a colored key word ("Hormozi style") come in a second request, once the captions exist:
  ONE `SetTextStyle` on all caption clips.
- Captions OR key-word titles, never both stacked. Key-word titles only for the hook and for a striking number.

Impact (one every 10 s at most)
- Reveal or punchline: `PunchIn` + `shake` `impact` + `flash` `white` on the clip that starts on the hit.
- Comedy beat: `FreezeFrame` 0.5 to 1 s on the reaction, once per video.
- `SetSpeedCurve` `impact` on action footage only (gesture, cutaway), never on speech.

Sound
- `SetCleanVoice` 0.7 on the voice. Voice track `role: "voice"`, music ducking `amount_db` -18, music `SetClipFade`
  out 0.5 s at the end.

Format
- Horizontal to vertical: `SetSequenceSettings` 1080x1920, `conform: fill`; say the crop is centered. If the speaker
  sits off-center, shift `position.x` after one `look_sequence`.

Check (once)
- `look_sequence` at 3 frames, `size` 512: frame 0 (hook), one caption, one impact. Fix what you see; do not look
  again.

Never
- Transitions between jump cuts: hard cuts only. Shake or flash on every cut. On-screen words the speaker did not
  say, except the hook title. A cut that changes the meaning of a sentence.
