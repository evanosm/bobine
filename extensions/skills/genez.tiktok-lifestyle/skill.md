TikTok lifestyle: one take (selfie, dance, lip-sync, short sketch), beauty or hair tutorial, GRWM, two-person
challenge. Almost no editing: the take, the sound and one line of text do the work. Completes `TikTok`; these values win.
If the video is a story cut from many clips with a voice-over, use `TikTok: vlog` instead.

Decide first
- One source clip under 18 s, or a take that already works: NO cut, NO effect. Do not trim, zoom or speed it. Say
  "this take stands as it is" and add at most one text.
- Tutorial, GRWM, UGC, challenge (40 s or more): light jump cuts. Two to three cuts per 10 s, shots 1.5 to 4.5 s,
  never two consecutive shots of the same length, never over 6 cuts per 10 s.
- Cut on sentence ends, breaths and step changes (hair, makeup, product), never mid-word.

Hook
- Frame 0 shows a face or an action in medium to close framing. No intro, no logo, no wide establishing shot.
- Tutorial: show before then after in the first 2 s (cut at about 1.5 s) and name it in a title.

Text (white, still, cut in and cut out)
- No animation on any text: no `AddTransition`, no reveal, no animator. Hard in, hard out. One font family:
  Montserrat weight 600 to 700 (or Poppins; Nunito for a rounder feel).
- Situation text (the joke or context, a "meme" line): 8 to 11 words, 2 to 3 lines, `max_width` 60 to 80 % of 1080.
  `font_size` 2.5 to 3 % of 1920 (48 to 58), fill `#FFFFFF`, soft shadow `rgba(0,0,0,0.4)`, no stroke. Centre at
  22, 48 or 65 % from the top (vary it). Starts at frame 0, stays to the end. Sentence case or lowercase.
- Step label (tutorial): 1 to 6 words, 2 to 2.8 %, same font and size for every label, centre at 15 % or 62 to 68 %.
  Visible at least 1.5 s, on the gesture it names, gone at the next cut.
- Title (tutorial, GRWM): 2 to 4 words per line, 3 lines, narrow block (35 to 45 % of width), about 2.3 %,
  centre at 15 to 22 % from the top, 1.5 to 2.5 s.
- Position: `AddTextClip.position.y` = (percent - 50) / 100 x 1920 px from the centre. Nothing in the bottom 12 % or
  right 12 %.
- NO captions, even on a 2 minute spoken video: skip `add_captions`. A second color only if it matches the outfit
  or product.

Layout
- Two people and a wide fixed shot (challenge): hard cut to a close shot of one person
  (`SetClipProp` `scale` 1.6 to 2.5 on the cut clip), 1 to 2.5 s, then back. At most once every 4 s, no animated zoom.
- Screen or phone insert: still, full frame or 50 to 55 % wide, cut in and out.

Effects
- Default none. Allowed: `AddEffect` `directional_blur` on a real whip pan (0.2 to 0.5 s), `PunchIn` `amount` 15 to 30 on a laugh
  or a fall, once per 10 s at most. Colour: `AddEffect` `color` preset `bright`, `temperature` +0.1; product stays
  the most saturated thing. No grain, glitch, flash, glow, speed ramp, slow motion.

Sound
- Lip-sync or dance: land the main gesture on a strong beat, 2 frames tolerance. Spoken video: voice stays the
  track, `SetCleanVoice` 0.6, no music added.
- End on the last word or the last beat, `SetClipFade` under 0.1 s. No end title, no call to action, unless it is a
  product tutorial: a text of 9 words at most in the last 3 s.

Variety
- Flavor A: single take 5 to 15 s, no text at all or one centred line.
- Flavor B: tutorial with title, before/after and step labels.
- Flavor C: two-person challenge, close shots, a score text top left and top right at 15 %, a short result title.
- Flavor D: wide-angle scenery, long shots of 14 to 24 s, rare condensed uppercase text (`Bebas Neue`).
Change text position, casing, line count and shot lengths from one video to the next.

What Bobine cannot do yet
- Skin smoothing, fisheye lens, LED sign: say so, do not fake them with blur or `Filter`.
- Hiding a cut in a body turn: propose it, do not promise it.

Never
- Word-by-word or big yellow captions. Bounce, slide or typed titles. Thick stroke, colored box, neon on text.
- Cuts "for rhythm" on a self-sufficient take. Decorative transitions. Intro, logo, end card.
