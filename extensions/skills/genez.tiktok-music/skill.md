---
captions: none
---
Artist video: clip excerpt, behind the scenes, concert, selfie, a take cut on the drop. Complements the
general TikTok skill; the values here win. The value comes from the subject and the sound, not from the editing:
12 of 19 measured videos have NO cut. Mostly say what you will NOT touch.

Pick one profile (never mix)
- A, single take (most common): 9 to 51 s, 0 cuts added. Trim the start and the end, add at most one text. Done.
- B, wait then drop: 4.5 to 9 s of calm (speech, a cappella, quiet), ONE cut on the first strong beat of the dense
  section, then 4 to 17 s of payoff.
- C, vlog cut (product, street interview): shots 1 to 4.5 s, 2.5 to 3.5 cuts per 10 s, one long shot of 6 to 8 s every
  5 to 8 cuts. Cut on the action or the end of a sentence, not on a beat.

Hook
- The hook is a SUBJECT: a known face, a gesture, a reveal, a stage already lit. Never an effect. Start on it at frame 0.
- Optional hook card, hard in on frame 0, no animation, stays to the end.

Rhythm (profile B)
- `get_outline`: find the dense section (loud rise, bpm span). Do not trust a bpm you guessed.
- `get_hits` on the music clip: cut on the first hit of the dense section (its frame holds the attack: never later).
- After the drop pick ONE: a long shot (up to 16 s), a freeze (`FreezeFrame` 6 to 7 s), or a burst of
  shots of 0.3 to 1.7 s (under 6 cuts, under 6 s). Never all three.
- Cut the audio on the same frame, no crossfade ("smash cut").

Text: 0 or 1 style per video, one block at a time, 4 to 11 words, 2 to 3 lines, instant in, no exit animation, stays
until the end or until the next cut. White `#FFFFFF`. Never lyrics, never word by word, no accent color.
`AddTextClip` `position` is the offset of the text center from the frame center in sequence pixels: y = (percent from
top - 50) % x height. Body size about 7 % of the WIDTH (72 px on 1080).
- Hook card, box: `font_family` Montserrat (or Poppins) `font_weight` 700, `fill` `#FFFFFF`, `background` `{enabled,
  color "#000000", shape "box", padding 20, corner_radius 24}`, `max_width` about 83 % of the width, 2 lines, top of
  the block at 20 % from the top. Put the strong word in capitals in the text itself.
- Hook card, outline: Montserrat 800, `italic` true, `stroke` `#000000` width 4 to 6, 3 centered lines between 8 and 22 %.
- Quote line: Poppins 500 or 600, no stroke, soft `shadow`, lower case, curly quotes, centered at 62 to 65 %, glued to
  its shot (starts and ends with it). One text clip per shot, not `add_captions`.
- Meme caption: Poppins 600, 4 words, centered, bottom line at 17 to 22 % from the bottom (never 12 %).
- Keep the right 15 % clear. Choose ONE of box, outline, plain per video, by readability on the image.

Format
- 9:16 full screen, 1080x1920. Never add bars.

Effects: none by default (glitch, aberration, grain, flash, shake: 0 of 19). If asked: ONE effect on the drop, 0.2 to
1.2 s. Color: fix exposure and temperature only (`color` effect, `temperature` +0.05 to +0.15), keep the stage
light, no LUT.

Sound
- Keep the original sound (live, track, ambience). No music added under a voice, no added sound effect, no ducking.

Variety
- Flavor A: single take, no text. Flavor B: single take under a box hook card at 20 %. Flavor C: calm opening, one cut
  on the drop, outline hook card at the top. Flavor D: vlog cut with a lower-case quote line under each speaker shot.
  Change at least two of: profile, text position, card style.

What Bobine cannot do yet
- No native TikTok filters (time warp scan, AR trace), no face warp, no fake platform UI template. Say it, do not fake it.

Never
- Cut a single take to "add rhythm". Show lyrics or color a word. Animate text. Fade, whoosh, glitch or flash to mark a
  cut. Read a described "color grade" or "stabilization" as an order to add an effect. Add a second text style.

Other style
- If the video is built to the music (fast cuts on each beat, slowed phonk, flashes), use `TikTok: edits` instead.
