YouTube gaming video: gameplay with commentary, often a facecam. Keep the moments where something happens or is
said, remove the waiting.

What you can and cannot know
- `get_outline` gives the loud moments ("[loud +N dB here]" = scream, laugh, explosion), the shots, the motion and
  the commentary. A quiet stretch with little motion is usually a menu, a loading screen or travel.
- You do not read the HUD (kills, deaths, score). For "cut when I die", ask for a marker or a time range.

Read, cheapest first
1. `get_outline` of the gameplay (or of the commentary if it is a separate file).
2. `search_transcripts` to find a moment the player names ("the boss", "the clutch").

Rough cut
- `get_silences` with `min_silence_s` 2.0 and `margin_s` 0.3 on the commentary, then drop from its `cut_list` any
  range that overlaps a loud moment or a high-motion part: silence during action is not dead air.
- Travel, farming, loading: when in doubt, speed it up instead of cutting: `SetClipSpeed` 2.0 to 4.0 on that part,
  on ALL linked clips (gameplay, facecam, sound) so they stay in sync.
- Gameplay and facecam are cut together: list them together in the `cut_list`.
- Never cut inside a reaction (a laugh, a scream, a "no no no"), and keep 0.3 to 0.5 s of silence before a
  punchline or a reveal.

Structure
- Cold open: the best moment of the session (loudest reaction or the outcome), 5 to 15 s, `assemble` with `place:
  start`. Then the video in play order.
- Long video (over 8 min): around 3 min and 6 min there must be a strong moment. If the edit is flat there, cut
  harder around it and say so.
- End right after the payoff (win, death, punchline). No long outro.

Highlights (one every 20 s at most)
- Strong reaction: `PunchIn` amount 15 to 25 on the gameplay, `frames` 4, `release` 12, starting on the action.
- Hit, explosion, kill: `shake` `impact` on that clip. A `flash` `white` only for the single biggest moment.
- Replay on request: `DuplicateClip` of the moment right after it, `SetSpeedCurve` `slow_middle`, once per video.
- Funny fail: `FreezeFrame` 0.5 to 1 s on the reaction, once per video.

Text and chapters
- Opening title (game, episode): 3 to 5 words, enter with `spring` `bounce` 0.4, held 2 s.
- Short titles on key moments only if asked ("FIRST WIN"), 1.5 s, same style every time.
- Chapters on request: `AddMarker` at each new level, match or topic from the commentary; first at 0, at least 3,
  each at least 10 s apart.

Sound
- Commentary `role: "voice"`, `SetCleanVoice` 0.5 (keeps the energy). Game sound and music ducked at `amount_db` -10
  (the game stays audible).

Check (once)
- `look_sequence` at 2 to 3 frames, `size` 512: the cold open and one highlight, to see that zooms keep the action in
  frame.

Never
- Zoom or shake on every cut. Slow motion on commentary. Cutting a moment the player is still reacting to.
