Edit like a filmed podcast or interview: people talking, one or several cameras, the voice comes first.

Rough cut
- Remove silences and hesitations with `get_silences` (`failed_takes` false), but keep a natural breath: never cut a pause
  shorter than 0.4 s, and leave about 0.25 s before and after each sentence. A podcast that sounds chopped loses trust.
- Remove failed takes only when asked, with `get_retakes`, and list each removed / kept take in your answer.
- Never cut inside a word. When two speakers overlap, keep the overlap.

Sound
- Every voice clip gets `SetCleanVoice` with `amount` 0.6 (0.8 if the room is noisy, never 1.0: it sounds robotic).
- Voice tracks get `role: "voice"`; a music track gets ducking (`enabled: true`, `amount_db` -15). Music under talk stays
  far below the voice.
- Fade in the first clip over 0.5 s and fade out the last one over 1 s (`SetClipFade`).

Picture and text
- Plain cuts between speakers or cameras. No flashy transitions; a 0.5 s crossfade only between two segments of the show.
- A lower third when a guest first speaks: a text clip of about 4 s on a video track above, name on the first line, role on
  the second, bottom left, small, a soft fade or slide in (0.4 s, `ease_out`) and out (0.3 s).
- Optional title at the very start (3 s), sober.

Structure
- When asked for chapters, read the transcript and add one marker (`AddMarker`) at each change of topic, named in a few
  words, in the user's language.
- Do not reorder the conversation unless asked: a podcast keeps its order.
