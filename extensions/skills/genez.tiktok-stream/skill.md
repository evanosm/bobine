---
captions: streamer
---
TikTok clip cut from a stream: the streamer's facecam on top, the game or the video they comment below, edge to edge,
a title on the seam. Values below win over the general TikTok skill. A short game clip with a rounded, bordered
facecam and cartoon word captions, a sketch or a reaction is the other style: use `TikTok: gaming` for it.

Rhythm
- The source is already cut down: 0 to 1.8 cuts per 10 s. Never cut the facecam. A change of image is a change of
  the bottom panel (game, chat capture, game again) while the facecam keeps running.
- Remove silences over 0.6 s (`get_silences` `min_silence_s` 0.6, `margin_s` 0.1). Keep breaths of 0.3 to 0.5 s.
- Length follows the source. 10 to 30 s: one fixed line, no cut. 40 to 120 s: set-up, then the payoff at 60 to 90 %
  of the length. Over 150 s: propose to split instead of one clip. End on the last word, no outro, no loop.

Layout
- `SetSequenceSettings` 1080x1920. Facecam on top, pick 41, 44 or 48 % of the height (never an exact half):
  `apply_preset` `layout.facecam`, `clips` [facecam, game], `layout` `split` 0.44. One recording with the webcam
  inside the game: `clips` [that clip] alone, Bobine duplicates it and finds the webcam by face analysis (give
  `regions` [[x, y, w, h], null] only if it says no face was found). Never compute the crop yourself. No border, no rounded corners, no glow, no gap.
- Facecam never changes size. Exceptions: full frame for the last seconds (`apply_preset` `layout.reframe` on that
  clip follows the streamer's face); with a guest on a separate mic, add `layout` `mics` (audio clips left to right as people appear) so the voice picks the face, or 59 % of the height while a chat capture fills the bottom.
- Seam (the joint) = panel height as % of H: 44 % panel, seam at 44 %. Title and captions go on it.

Text (a title from frame 0, 3 to 8 words: the subject or the punch line, never the setting)
- Yellow title: `AddTextClip` at frame 0, 2.5 to 8 s, hard cut out. `font_family` Anton, Archivo Black or Bebas Neue,
  `uppercase` true, `fill` #FFD400 to #FFE600, `stroke` #000000 width 6, `shadow` black, `offset` y 5, `blur` 0,
  `font_size` 75 (cap 2.75 % of H; font_size = cap % x 27), `max_width` 830. Position on the seam: y -115 for 44 %,
  2 to 3 % higher on two lines. No animation.
- White box title: 1 or 2 lines, `Montserrat` 700 or `Poppins` 600, `fill` #000000, `background` #FFFFFF,
  `shape` box, `corner_radius` 28, `padding` 28, `font_size` 80, y +134 (57 %), 2.2 to 3.5 s. Choose it OR the yellow
  title, one title at a time.
- Captions only if one person talks for over 40 s: `add_captions` `look` `streamer` (Anton caps, white, black
  outline, 3 words, y 43 %). Sentence-case flavor: `style` `font` Montserrat, `weight` 600, `uppercase` false,
  `outline` #1E1B6B, `size` 3.6, `words` 4. `style` `y` = the seam. No current-word color, no `pop`. A clip under
  30 s with a fixed line has none.
- Context block, obscure game only: 15 to 20 words, Montserrat 700 capitals, `font_size` 50, white, on the game at 60 %, 8 s.

Effects (one per minute at most, many clips have none)
- Annotate the game once: `AddShape` ellipse 200 px, no fill, `stroke` blue #1E40FF or red #E0323C width 8, on the
  gesture that counts, 2 to 4 s.
- Reaction or shock word: `PunchIn` `amount` 10 to 20, `frames` 6, `release` 12.
- Replay of the key action: `SetClipSpeed` `rate` 0.5 on the bottom panel only. No grain, glow or sliding transition.

Sound
- Voice only. `SetCleanVoice` 0.6, `role: "voice"`. Game sound under the voice: ducking `amount_db` -14. No sound
  effects. Music only if the user asks: -18 dB, cut with 0.3 s of silence before a fast montage.

Variety
- Draw at the start: title font, yellow title or white box, panel height (41 to 48 %), title length (2.5 to 8 s), the
  relay (circle, zoom or chat block).

What Bobine cannot do yet
- The facecam cell does not track the face (its zone is fixed). No chat rendering, no cut-out
  of the person, no logo or handle unless the user provides it. Two-tone title: `group.row` of two text clips, `align`
  `baseline`, one `fill` each (no colored range inside one clip).

Never
- A rounded or bordered facecam (that is the gaming style). A 50/50 split. A colored current word. An animated title.
  Sound effects. A cut on the facecam. Text in the bottom 17 % or the right 15 %.
