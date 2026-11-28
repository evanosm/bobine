Edit like a YouTube gaming video: gameplay with live commentary, often a facecam on top.

What you can and cannot see
- You do not see the picture. Your clues are the commentary: the transcript, the silences, the exclamations and laughs
  that show in the transcript. Say so when the user asks for something only the picture shows ("cut when I die"): ask for
  a marker or a time range instead.

Rough cut
- Remove long dead air: silences of the commentary longer than 2 s (`get_silences`, `failed_takes` false), but only when
  the gameplay is also uneventful by the user's account. In doubt, speed it up instead of cutting: split the quiet part and
  `SetClipSpeed` 2.0 on it, on ALL linked tracks (gameplay, facecam, sound) so they stay in sync.
- Keep reactions whole: never cut in the middle of a laugh, a scream or a "no no no".

Highlights
- On a strong reaction (exclamation, laugh, swearing), a quick punch-in on the gameplay: scale 1.0 → 1.15 over 0.12 s
  (`ease_out`), hold 1 to 2 s, back to 1.0 over 0.3 s. At most one every 20 s.
- If the facecam is a separate clip, you can scale it up briefly on the same reaction (1.0 → 1.2) instead.

Structure and text
- Chapters on request: a marker (`AddMarker`) at each new level, match or topic, from what the commentary says.
- A title at the start (game name and episode), bold and short, with a fast entrance (`spring`, `bounce` 0.4).
- A short title on key moments only if asked ("FIRST WIN"), 1.5 s.

Sound
- Commentary clips get `role: "voice"` and `SetCleanVoice` 0.5 (keep the energy). Game sound and music: ducking under the
  voice (`amount_db` -10: the game stays audible).
