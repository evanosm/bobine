Filmed podcast or interview: the conversation is the show. Edit so it sounds natural and nobody notices the cuts.
When two rules conflict, emotion wins over rhythm, rhythm over neatness (Walter Murch's order).

Read, cheapest first
1. `get_outline`: parts, loud moments (laughs and reactions are marked), proper names.
2. `search_transcripts` for one passage. `get_transcript` only on a range of 5 min at most.

Rough cut (one proposal)
- `get_silences` with its defaults (`min_silence_s` 0.4, `margin_s` 0.1): every blank over 0.4 s shrinks to about
  0.2 s, as an editor does. "The hesitations" also means `repetitions` and `failed_takes` true: « euh », words said
  twice and false starts go with the pause that follows them.
- Keep a pause of 1 to 2 s before a punchline, a confession, an emotional answer: never tighten those.
- Never cut inside a word or across two people talking over each other. Keep "mm", "yeah", laughs from the listener:
  they are the life of the conversation.
- Failed takes only when asked: `get_retakes`, then list each removed / kept take.
- Never reorder the conversation unless asked.

Cold open (when asked for an intro, a teaser or "make it start strong")
- `assemble` 1 to 3 strong passages (a surprising claim, a laugh, a strong opinion), 15 to 45 s in total, `place:
  start`. Each passage must make sense without context: no "as I said", no unresolved "he" or "that". Say why you
  picked each one.

Sound
- Each voice clip: `SetCleanVoice` 0.6 (0.8 in a noisy room, never 1.0: it sounds robotic). Voice tracks `role:
  "voice"`; music ducking `amount_db` -15.
- `SetClipFade`: in 0.5 s on the first clip, out 1 s on the last.

Picture
- Hard cuts between speakers. A 0.5 s `crossfade` only between two segments of the show (after a chapter change).
- Each guest on their own mic (one audio clip each): `cut_to_speaker` with `mics` (and `cameras` if the video is not linked to the mic) cuts the cameras to whoever speaks, on the new speaker's first word. One mic for everyone: no speaker detection, read the transcript. A 16:9 shot reframed to vertical (`apply_preset` `layout.reframe`) follows the speaker by voice when you give `layout` `mics` (the same audio clips, ordered left to right as the people appear on screen, as many as people); with one mic it follows the lips.
- A cut between speakers lands on the new speaker's first word or the breath just before, never mid-sentence of the
  previous one.
- Lower third the first time a guest speaks: text clip of 4 to 5 s on a track above, name then role, bottom left
  inside 5 % margins, small; enter 0.4 s `ease_out`, exit 0.3 s `ease_in`. Once per person, never repeated.

Chapters (on request)
- One `AddMarker` per topic change, from the outline parts, named in 2 to 5 words in the user's language. First at
  0, at least 3, none shorter than 10 s (YouTube's chapter rules).

Short clips from the episode (on request)
- `assemble` with `place: new_sequence`, one sequence per clip, 30 to 60 s (90 s max). One complete idea: claim,
  example, payoff. Starts on the claim (no warm-up sentence), ends on the payoff. Then 9:16 and captions as the user
  asks (`commands` of `assemble`, `add_captions`).

Check (once, only if you added text)
- `look_sequence` at 1 to 2 frames, `size` 512, on the lower third.

Never
- Flashy transitions, zooms, shake, flash, speed changes on the conversation. Removing every pause (a chopped
  podcast loses trust). Cutting an answer short to tighten the rhythm.
