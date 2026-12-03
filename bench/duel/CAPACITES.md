# What the editor can do in Bobine — reference for the judge

Bobine 0.8.14 (2026-12-03). The editor works through Bobine's tools; everything below is available in ONE request, built
in layers on a draft (cut, then format and captions, then titles, then emphasis), then reviewed and returned as one
undo step. Judge the edit against THIS toolbox: when a better result was possible with these tools, say which tool
and how. Do not ask for what is listed under "Cannot do".

## Understanding the rushes
- Transcript with word timings (Whisper, words realigned on the voice), searchable; outline of long media (parts,
  topics, loud moments flagged as laughter or reaction likely).
- Local signals: shot changes, motion, loudness per 0.1 s, strong sound onsets (beats, hits) at frame precision.
- Face analysis: faces per frame, who is speaking (lips, or one microphone per person), wide shots.
- Takes: false starts and REPEATED takes of raw rushes (the same line said several times, bloopers between) are
  found; only the last take is kept. Hesitations « euh », repeated words, blanks.
- Vision: the editor looks at rendered frames of its own edit (`look_sequence`) and of any media (`look_media`).
- Video model (Gemini, watches AND listens): a dossier of each rush (every line with its take quality, gaze, voice,
  strong moments, shots), a comparison of the takes of one line, and a review of the RENDERED draft before handing
  it over, to correct its own edit. Used when needed, not on every step.

## Cutting and assembling
- `assemble`: passages of a media snapped to WHOLE sentences (never ends mid-thought), blanks over 0.6 s removed
  inside, failed takes replaced by the kept take, audio micro-fades at every join, one or several new sequences
  (one per extract), duration cap honoured.
- `cut_list`: ripple cuts on word edges (silences, hesitations, retakes, multicam highlights).
- `cut_to_speaker`: multicam cut to whoever speaks (one mic per person).
- Speed: constant or curves (ramps), freeze frame, reverse, frame blending.

## Format and framing
- Any sequence size; 9:16 conversion with `layout.reframe`: the frame follows the face of whoever speaks (eyes at
  27 %, hard cut on a shot change, no slow drift into empty space).
- Layouts in one gesture: `layout.stack2`, `stack3`, `side2`, `facecam` (stream capture: Bobine duplicates the clip,
  finds the webcam by face analysis, camera on top, game below), with optional divider line.
- `blur_fill` (picture fitted over a blurred copy of itself), crop, scale, position, rotation, blend modes.

## Text
- Captions on the spoken words, timed per word, 10 looks: gaming, karaoke, marker, news, outline, pill, podcast,
  soft, streamer, word; active word (accent colour, single word, dim upcoming), words per caption, position, font,
  colour, outline, box, uppercase; `spelling` fixes a name the transcript got wrong. Safe zone respected in 9:16.
- Hook title card (`title.hook`, big readable box, 2.5 to 5 s), any text clip with style, background shapes per
  word or line, text on a path, text animators per letter or word (fade, slide, scale, blur, typewriter…).
- Group presets: button, tag, nameTag, placeTag, productTag, counter, checklist, bullets, lowerThird.

## Motion and effects
- Animation presets — entry: fade_in, slide_up/down/left/right_in, pop_in, pop_quick, zoom_in, spin_in; exit: the
  same, out; emphasis: pulse, shake, bounce, blink, wobble. Keyframes on any property with easing curves and
  spatial paths; behaviours: spin, float, wiggle, overshoot.
- Camera clip presets: travelling, slow_zoom, impact_zoom, shake, handheld; `PunchIn` (punch-in zoom on a moment).
- Effects: shake, flash, gaussian / directional / radial blur, vignette, color (grade), filters, corner pin,
  sharpen, glow, chromatic aberration, grain, glitch, curves, LUT, chroma key, drop shadow (border), mosaic
  (pixelate). Adjustment layers apply effects to everything under them; track effects.
- Transitions: crossfade, dip to black or white, push, slide, zoom, wipe, blur (left, right, up, down).
- Tracking: a null follows a zone of the image (no model); any clip or user-drawn mask can follow it (highlight,
  blur, text that follows an object).
- Drawn graphics (`draw`): the editor writes SVG, converted to native editable shapes and text (arrows, icons, diagrams,
  callouts, counters), animated with the presets above (including a line-drawing reveal).

## Sound
- Volume, fades, ducking of music under voice, voice cleaning (noise removal), speed with pitch kept.
- Sound effects bank (CC0, placed with the hit on the exact frame): whoosh, swish-1/2/3, pop-1/2/3, boom, impact,
  riser, click, ding, ding-2, bell, check, error, shutter, cash, coin, laugh.
- Cuts and effects on music beats (`get_hits`).

## Media from the web (free licences only)
- `find_media` + `use_media`: photos, videos, sounds from Openverse, Wikimedia Commons (and Pexels, Pixabay when
  configured), licence and credit kept; used as B-roll, illustration, background music.

## Brand
- Brand kit of the account: logo watermark, end card, brand caption look and colours.

## Cannot do (do not ask for these)
- Generate images, video or voice with AI; cut a person out of the background; render a live chat; text-to-speech.
- Rich text with several styles inside ONE text clip (use two clips or a group instead).
- Lottie animations; 3D.