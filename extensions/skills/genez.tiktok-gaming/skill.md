---
captions: gaming
---
TikTok gaming video: game clip with a facecam, a sketch played in a game, or a reaction. Values below win over the
general TikTok skill. A recorded stream with a long commentary, a split edge to edge and a yellow title on the seam is
the other style: use `TikTok: stream clips` for it. Sketch or reaction without a game: stay here.

Decide the flavor first (one line, from `get_outline` and one `look_sequence`)
- Flavor A, game clip: facecam on top, game below, 15 to 40 s, one take.
- Flavor B, sketch: scenes played in a game or in real shots, dialogue, 60 to 180 s.
- Flavor C, reaction: someone reacting to a video, one question as title, 20 to 60 s.

Hook and rhythm
- Frame 0: the promise said out loud or the strongest image. Text in the first 3 s is rare; if any, on frame 0.
- Flavor A: 0 to 3 cuts. Under 30 s: no added cut, zoom or effect.
- Flavor B: 2 to 3 cuts per 10 s, faster in the last 15 to 30 s (up to 8). Cut on a change of place, a line, a
  shot or a scream, never on a breath.
- Keep 0.3 to 0.5 s of silence before a shout or a punchline.

Layout (flavor A)
- `SetSequenceSettings` 1080x1920, `conform: fill`, then `apply_preset` `layout.facecam` with `clips` [the stream
  clip] and `layout` `split` 0.33: Bobine duplicates the clip, finds the webcam by face analysis, puts it on top
  and the game below, cropped edge to edge. Never compute the crop, scale or position yourself.
  Game: no grade.
- Facecam border: `AddEffect` `drop_shadow` with `stroke_color` an orange (#FF7A1A) or one hue of the video,
  `stroke_size` 8, `softness` 12. If `look_sequence` shows nothing, drop it and say so.
- Facecam never changes size or place.
- Flavors B and C: a 16:9 shot of a person goes full frame with `apply_preset` `layout.reframe` (follows the face).

Text
- Word caption (flavor A): `add_captions` `look` `gaming` (Bangers caps, white, thick black outline, 2 words, y 35 %
  under the facecam). Variant: `style` `font` Archivo Black, `words` 3. 0.4 to 1.0 s each, never under 0.25 s. No
  `pop`, no bounce, no style command after it.
- Accent: one color for the whole video (yellow #F6C744, cyan #00E5FF or green #73FF73), on at most one word per
  group, only on a shouted word.
- Dialogue caption (flavor B): `add_captions` `look` `soft`, `style` `font` Montserrat or Nunito, `weight` 700,
  `size` 2.5, `y` 73, `words` 9: whole sentences, 2 lines max, white, soft shadow. Key word: second text clip,
  yellow #F6C744, rare.
- Place title (flavor B): 1 to 3 words, `Archivo Black` or `Anton`, black stroke, cream #EBE7D8, `font_size` 160, at
  the center, 2.5 to 3 s right after the first cut, no motion. Never with a dialogue line.
- Reaction title (flavor C): one question of 4 words, `Montserrat` 800, #FFFF00, no stroke, `font_size` 95, y -730
  (12 %), static from 0 to the end. No word captions then.

Effects (one strong effect per 20 s at most, 0.3 to 1.2 s, never two on one shot)
- Place change or jump scare: `glitch` preset `micro`, or `chromatic_aberration` `strong` 0.4 s.
- Reveal: `PunchIn` `amount` 10 to 20, `frames` 6, `release` 12, once per minute at most.
- Scream or shot: `shake` `impact`. Biggest moment only: `flash` `white`.
- Circle or arrow on a player, a car or an item that moves: `apply_preset` `track` on it (a frame of the game
  where it stands out), then `SetParent` the shape to the null (see `genez.motion`). Fast motion blur stops the track.
- Sketch: one tint per place (`color` or `curves`, 40 to 70 %), neutral between two.

Sound
- Voice `SetCleanVoice` 0.6, track `role: "voice"`. No music on flavor A. Music in a sketch: ducking `amount_db` -15.

Variety
- Change 3 of: caption font, accent color, caption height (33 to 40 %), group length, border color.

What Bobine cannot do yet
- No colored word inside a text, no pulsing border, no cut-out of the person, and Bob does not read
  the game HUD: effects and sounds (`place_sound`) go on times from the transcript or from the user.

Never
- Move or resize the facecam. A cut or zoom on a 20 s single take. Bouncing or animated captions. A title and word
  captions at once. Text in the bottom 17 % or the right 15 %. A copied game font.
