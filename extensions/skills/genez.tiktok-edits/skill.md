---
short_video: keep
captions: none
---
Viral edit on music (phonk, slowed funk): slow intro, then a drop of fast cuts, flashes and zooms. The most technical
style. Complements the general TikTok skill; the values here win. For an artist's own raw video use `TikTok: artist
and music` instead.

Plan from the music, not the picture
- `get_outline` of the music: bpm span and loud rise. Then `get_hits` on the music clip: the frame of each attack.
  Plan the cuts, then pass them as `near` to snap each one onto its attack.
- Length 13 to 30 s. Drop at 35 to 52 % of it. Intro: one 3 to 8 s shot, no rhythm cuts.

Hook
- Frame 0: the strongest image or the intro action. No title card.

Rhythm
- Drop: one shot per 0.5 to 0.9 s (one beat of 120 bpm = 0.5 s). Pattern: 4 short shots, then 1 of 2 beats. 2 or 3
  bursts of 0.18 to 0.3 s at most.
- THE rule: cut 0 to 3 frames BEFORE the attack (3 frames = 50 ms at 60 fps), never after: a `get_hits` frame holds
  the attack, so a cut there is already before it. Or land the strong image of
  the shot (impact, glance) on it.
- Play the drop twice: `DuplicateClip` the 4 to 8 s sequence, brighter second pass (+1 effect). No third pass.
- End on a white flash or a hard black, 0.3 to 0.5 s. No fade, no outro.

Speed
- Intro slow: `SetSpeedCurve` `preset` `slow_middle` (sound follows) on the strong action, or `SetClipSpeed` `rate` 0.4
  to 0.6. Entering the drop: `preset` `ramp_up` (40 % to 250 %). A hit: `preset` `impact` (300 %, 30 %, 300 %).
  Other presets cut the clip sound: music is on its own track.
- `PinSpeedFrame` `clip`, `frame_at`, `to`: the strong frame lands on the attack.
- `ReverseClip` `reversed` true on one 1 to 3 s shot, once at most.
- The music is already slowed: match speeds to its tempo.

Effects, as `AddEffect` `kind` + `preset`, then `SetEffect` for values; one every 2 to 5 cuts, 0.1 to 0.6 s
- `flash` (`white`): `strength` 0.8 to 1, `frames` 3 to 6 at 60 fps (2 to 4 at 30), `offset` 0, on the clip starting
  at the cut. 1 cut in 2 to 8.
- `punch_in` (`strong` or `beat`): `PunchIn` `amount` 10 to 20, `frames` 3, `release` 6 to 18. `repeat` (frames
  between hits) to chain them on a grid. 1 cut in 3.
- `directional_blur`: `length` 20 to 60, on the 1 to 3 frames around a cut.
- `shake` (`impact`): `amplitude` 4 to 12, `decay` 0.2 to 0.4, 1 kick in 4.
- `glow` (`neon`): `color` the dominant color of the shot, 0.3 to 0.8 s, on the drop.
- `chromatic_aberration` (`strong`) 4 to 6 px, 0.2 to 1 s, on the drop and the end card. `grain` (`film`) light.
- First drop shot gets the most (flash + punch + blur + glow). Next ones: 0 to 2. Never on every shot.
- Grade, on the whole drop: `curves` (`contrast`), `color` `contrast` +0.2 to +0.5, `saturation` +0.15 to +0.4,
  `vignette` (`cinema`) `amount` 0.3 to 0.6. Black and white (`color` `saturation` -1) once, 0.5 to
  6 s, cut out on a flash, never the whole drop.

Format: `SetSequenceSettings` 1080x1080, 1080x1350 or 1080x1440, `conform` `fill`; `fps` 60 if
the source allows. Text: nothing in the bottom 20 % or right 15 %.

Text: 0 to 3 pieces, small, centered at 40 to 52 %, instant 0.1 s pop, no animation.
- Line: `font_family` Anton or Montserrat 800, `font_size` 3 to 4.5 % of the height, `uppercase` true, `fill`
  `#FFFFFF`, `glow` `{enabled, color of the shot, radius 3 to 8}` or `stroke` `#000000` width 4. Only if the source is
  a dialogue: `add_captions`, then one `SetTextStyle`.
- Signature: 1 to 1.5 s in the middle, OR a 2 s glowing logo at the end, never both.

Sound: music on its own track (`role: "music"`), cut hard after a dialogue intro, no fade.
Effects (6 edits in 20 use them, never on every cut): `place_sound` `riser` ending ON the drop frame (its strike is
its last frame), `impact` or `boom` ON the drop, `gain_db` -6. Elsewhere the music carries the edit.

Variety: draw at random font (Anton, Archivo Black, Montserrat 800, Poppins 700), glow color, text height (40, 45,
50 %), intro slow length (3 to 8 s), drop position, and the 3 effects of the first shot.

Light leaks and particles shot on black: put the clip above, `SetBlendMode` `screen` (or `add`); on white, `multiply`. Bob cannot import them: the user provides the file.

What Bobine cannot do yet: no negative or face warp, no
optical-flow slow motion (slow motion may stutter on 30 fps). Say it, do not fake it.

Never: 9:16 by default, crossfade inside the drop, B&W on the whole drop, a flash or glow on every shot, a cut after
the attack, a forced loop, bounce or word-by-word text.
