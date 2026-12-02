---
captions: soft
---
Comedy TikTok: a sketch, a single-take gag, or a talky edit (one person playing every role, a commented clip). The
laugh comes from acting and sound, not from editing. Use this skill when no brand or product is the subject. If a
brand, a product or a price is the subject (even as a sketch), prefer `TikTok: brand ad`.

First, count the cuts
- Source is one take or 1 to 2 shots: add NO cut (8 popular comedy videos in 20 have none). Target 0 to 1.6 cuts per
  10 s.
- Source is dialogue or back-and-forth: 1.2 to 5 cuts per 10 s, one shot per line (1 to 3 s), cut on the first word
  of the next line. Two-shot gag (real vs parody, before vs after): put the break at 45 to 55 % of the duration.
- Never cut inside a reaction: cut 0 to 3 frames before it starts, or right after the gesture ends.

Hook
- The gag or the situation is on frame 0. No greeting. First cut at 1.5 to 5 s in a cut edit, 12 to 15 s
  of one shot in a silent sketch.
- Silent sketch (a gesture is the joke): no title.

Timing (this style lives here)
- Before the punchline: 0.35 to 0.7 s of silence or very low sound. Longer and the joke dies. Never trim it.
- `FreezeFrame` `duration` 0.8 to 0.93 s on a hesitation or a look, with the sound cut: once per video at most.
- Last beat 0.9 to 4.5 s before the end, on the visible consequence. No outro, no fade.

Text (functional: place, quote, label)
- Title box: Montserrat 700 or Poppins 600, `font_size` 46 to 64, `fill` `#000000`, `background` `enabled` `#FFFFFF`
  `shape` `box`, `corner_radius` 24 to 32, `padding` 20 to 28, no stroke, `max_width` 55 to 80 % of the width.
  3 to 9 words, sentence case, 2 lines if over 6 words. `AddTextClip` at frame 0, no animation, ends on a
  cut. `position.y` -690 to -560 (14 to 21 % from the top), or -60 to 20 on the seam of a split screen.
- Camp pill (for "A vs B" titles): one text clip per camp, `background` `#2F95E8` for one camp and `#E0323C` for
  the other, white text, no stroke. Swap the clip on each cut, never a transition.
- Line caption: `add_captions` (only if people speak), then ONE `SetTextStyle`: Montserrat 600, `font_size` 56 to 70,
  `fill` `#FFFFFF`, `stroke` `enabled` `#000000` `width` 3, `reveal_effect` `appear`. One block per sentence, 3 to 6 words,
  1 to 2 lines, between 55 and 68 % of the height. No emoji, no word-by-word.
- Label (one word per shot): Anton, `font_size` 70 to 80, white, `stroke` 4, centered, one shot long.
- One text at a time, nothing in the bottom 20 % or the right 12 %.

Effects (one visible every 5 s at most)
- `PunchIn` `amount` 8 to 10, `frames` 6, `release` 8, on the shock word or the title. Not on every cut.
- Hard cuts. No transition, glitch, glow, grain, chromatic aberration.
- Colour: natural. A warmer shot against a cooler one (`AddEffect` `kind` `color`, `temperature` 0.05 to 0.1) only if the cut
  opposes two states (real vs parody).
- Split screen (source above, you below, 50/50): two video tracks, `apply_preset` `layout.stack2`, title on
  the seam. Full screen again for inserts.

Sound
- Silent sketch: keep the direct sound, no music. Impact sounds are the joke, never lower them.
- A missing hit: `place_sound` (`impact`, `boom`, `pop-1`..`pop-3`, `error` for a wrong answer, `laugh`) ON the
  punchline frame (from `get_transcript` words or `get_hits`), `gain_db` -3 to -8 under the voice. One per beat of
  the joke, 1 to 3 per video, never on every cut.
- Music, if any: `SetTrackState` `role` `music`, ducking `amount_db` -12 to -18, cut dead at a world change,
  never faded. Voice: `SetCleanVoice` 0.5, `role` `voice`.

Variety
- Flavor A: mute single take, no text, one cut at most. Flavor B: one actor, every line a cut of 1.4 to 1.9 s, fixed
  title on top, one insert as a gag. Flavor C: split screen, title on the seam, source quote then the reaction.
  Flavor D: selfie, one take, 0.9 s freeze on the hesitation. Change font, title position and shape
  from the last video.

What Bobine cannot do yet
- Whip pan, flames, 3D symbols, particles: not available. Do not fake them with shake or glow.
- Record scratch: not in the bank (laugh, impact, boom, pop, error are).

Never
- Add cuts to a one-take sketch. Music over a silent sketch. Animate a title. Zoom or shake on every cut. A cut
  that explains the joke. A pause over 0.7 s before the punchline. Caption a silent sketch.
