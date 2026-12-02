---
captions: soft
---
TikTok vlog: first-person footage (selfie at arm's length, POV, walk and talk) cut into a story, a challenge or a day,
with a voice-over or live voice. Completes `TikTok`; these values win, in particular there are no jump cuts on every
breath and no uppercase captions. Single take of 20 s or less, or a tutorial? Use `TikTok: lifestyle` instead.

Decide first
- Pick one family from the outline: narrated story (4 to 6 cuts per 10 s), stay or visit (up to 10),
  sketch or reaction (0 to 2), mood on music (cuts on beats). Set the rhythm from the family.
- Sketch or a single take that works: do not cut it.

Hook
- Text from frame 0, 2 to 7 words, plus a first shot already moving (walk, selfie, backing up). No greeting, logo or
  channel title.

Rhythm
- Story: shots 1 to 2 s. In a burst (counter, packing, countdown) 0.3 to 0.5 s for at most 2 s. An explaining shot
  up to 7 s. Cut on the START of a word or phrase, or on a place or action change.
- Vary scale: never three shots of the same size in a row. A POV detail of 0.6 to 1.5 s every 3 to 5 shots.
- Music edit: cut 0 to 2 frames before the beat (one beat = 60 / bpm s). Walk and talk: cuts on breaths
  and room changes, about 3 s.

Text (max 3 styles in the video, ONE accent color)
- Hook title: Montserrat 700, `font_size` 5 to 6 % of 1920 (96 to 115), fill `#FFFFFF`, soft shadow `rgba(0,0,0,0.4)`,
  no stroke. Centre at 8 to 15 % from the top (right side if the face is left). Sentence case. Still. Gone between
  1.2 and 3 s, or kept to the end on a sketch. Accent word, if any: `#FFE600` yellow or `#00E048` green.
- Spoken words: `add_captions` `look` `soft`, `style` `font` Montserrat, `weight` 500, `size` 4.5, `words` 1 (2 to
  3 if fast), `y` 63 to 82: white, soft shadow, no stroke, no box, lowercase. Yellow current word on a challenge:
  `active` `accent`, `active_color` #FFE600. Never together with a hook title still on screen.
  Only on a narrated story; skip on sketch, mood and live walk and talk.
- Sketch text: 3 to 9 words, 2 to 5 lines, 2.5 to 4 %, white, centre at 18 to 27 %, from frame 0 to the end.
- End card (optional): one black line card of 1 to 3 s, one line. Position: `AddTextClip.position.y` = (percent - 50)
  / 100 x 1920 px from the centre.

Effects (one visible effect per video, tied to an event)
- Slow zoom on a musical part: two `SetKeyframe` on `scale`, 100 to 106 % over 10 s. Surprise or danger: glitch for
  0.2 s. Camera whip: `directional_blur`. Light `PunchIn` on a threat or reveal.
- Colour on the whole video: `AddEffect` `color` preset `bright` or `auto_soft`, `temperature` +0.1. Desaturated
  "edit" look (saturation -0.4, `AddEffect` `vignette` 0.15) on a musical part only.
- Transitions are hard cuts. Exceptions: `AddTransition` `dip_to_black` 0.5 to 1 s at the very end.

Sound
- Music under voice: ducking `amount_db` -15 on the music track (`SetTrackState` `ducking`, voice track `role: "voice"`),
  `SetCleanVoice` 0.6. No music at all on a raw-sound sketch.
- Light touches only: `place_sound` `pop-1` on a text appearing, `ding` on a check item (`group.checklist`),
  `swish-2` on a quick shot change, `gain_db` -8. None on a raw-sound sketch.
- Keep a 1 to 1.6 s silence before the punchline. End: sharp stop or `SetClipFade` 0.5 s.

Variety
- Flavor A: narrated challenge, one step text per stage, light word-by-word captions, burst cuts.
- Flavor B: raw-sound sketch, one still text, no music, 0 to 2 cuts.
- Flavor C: dense stay, POV and selfie, 1 s shots, no text, warm colour, folk music.
- Flavor D: music mood, 1.3 s shots on the beat, very soft text.

What Bobine cannot do yet
- A counter that climbs by itself (set each number on its own clip), a comment sticker: say so. Check list: `group.checklist`; red arrow: see `genez.motion`.
- Drawing the blur mask yourself: the user draws it, you link it (see below).

Tracking
- Text that follows a door or an object, a face to blur: `apply_preset` `track` on it, then the recipes of
  `genez.motion` (`SetParent` for a text or an arrow, `SetMaskParent` for the user's mask on a mosaic effect layer).

Never
- Bold outlined captions. A transition or effect on every cut. Grain, glow or aberration all the time.
- Greeting, logo or lower third before the hook. Hook title over 7 words, caption over 3. Outro.
