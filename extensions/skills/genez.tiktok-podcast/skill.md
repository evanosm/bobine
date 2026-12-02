---
captions: podcast
---
Vertical clip cut from a podcast or an interview: captions and camera switches carry it, the sound stays natural.
Adds to the general TikTok skill; values here win. The `Filmed podcast` skill is for the long episode (pauses of 1 to
2 s, cold open, chapters, 30 to 60 s clips); for a vertical clip these rules replace it. For a news video with
labels and sources, prefer `TikTok: news`.

Hook
- Do NOT reorder: start on the host's question or the opening sentence, in order. No cold quote first unless asked.
- Opening title box on frame 0 when the topic is not obvious: a question or an order, 8 to 14 words, no animation.
  First cut at 2 to 5 s, on the first word of the answer.
- Two voices and two cameras: open on a split-screen for the first 3 s (host top, guest bottom, 50/50) with the title
  box on the seam (y 47 to 55 %).

Rhythm
- Cut on the first word of the new speaker, and start their caption on that same word. Reaction cut (laugh, frown):
  0.5 to 1.5 s, never inside the other person's sentence. 1.4 to 2 cuts per 10 s, up to 4 with split-screen.
- `get_silences` `min_silence_s` 0.5, `margin_s` 0.08: every blank over 1 s goes down to 0.3 to 0.5 s; breaths of 0.3
  to 0.9 s stay. Pause before the punchline: 0.4 to 1 s, never 2 s.
- Target 15 to 60 s. End 1.5 to 2 s after the last line (laugh or reaction), no conclusion, no fade.

Format
- `SetSequenceSettings` 1080x1920 `conform: fill`, then `apply_preset` `layout.reframe` on the clips: Bobine finds
  the faces, follows whoever speaks (clean cut on a change, 2 s shots at least), eyes at 27 %. `layout` `follow`
  `main` keeps the host. With one mic per person, give `layout` `mics`
  (their audio clips, left to right as the people appear, as many as people): the voice picks who is followed, the lips only
  serve with one mic. A 16:9 map or capture stays 16:9, centered on black: do not reframe it.
- The split: two clips on two tracks, then `apply_preset` `layout.stack2` (host first). Optional thin line: `gap`
  3, `layout` `line` one accent color.

Text
- Title box: Montserrat 700 or Poppins 600, 2.2 to 3 % size (42 to 58 px), black on `#FFFFFF`, `background` `box`,
  `corner_radius` 12, `max_width` 70 to 86 % of the width. Y in `position` = (percent - 50) x 19.2. On a single shot
  it sits low (74 to 78 %) and stays the whole clip; on a split it leaves on the first cut.
- Caption: `add_captions` `look` `podcast` (Montserrat 900 italic, white, black outline, current word in acid
  yellow, 3 words, y 58 %). Flavor A: `style` `uppercase` true, `words` 6. Without word color: `active` `none`. On a
  split, `style` `y` = the seam. Never in the bottom 25 % or the right 12 %. No other style command after it.
- Name label: once per guest at their first words, 4 to 6 s, small (1.5 to 2 %), name in bold white above the role,
  left at x 8 %, y 73 to 77 %, under the caption.
- Illustrate what is named (a film, brand, place): 2 to 4 s of the user's own image, full frame or lower half,
  caption on top, at most one per 8 to 12 s. No image available: say so.

Effects and sound
- At most one effect per 8 to 10 s outside the split: `PunchIn` amount 15 to 20, `frames` 6, `release` 12 on a shout or a
  "what?"; slow zoom 100 to 120 % over 2 to 3 s on the last line. No fade, glitch, glow, grain, shake.
- Voice `SetCleanVoice` 0.6, `role: "voice"`, one continuous sound across camera cuts. No music; if asked, a pad
  18 to 22 dB under the voice (`amount_db` -20), no beat.

Variety
- A: split opening, title on the seam, caption blocks in white caps. B: single face, low title, small captions.
  C: raw 3 to 4 line caption block on a nearly fixed shot, no title. Vary font, accent and caption height.
- Brand kit (`brand` in the editor state): the show's fixed watermark for the whole clip, `apply_preset`
  `brand.watermark` (or `brand.apply` with its end card); its font and accent win over the variety above.

What Bobine cannot do yet
- Speaker detection by voice only with one mic per person (`cut_to_speaker`, `mics`; `layout.reframe` with `layout` `mics`), else by the lips (`layout.reframe`); no speaker
  names in the transcript (else ask who speaks when), no cutout photos,
  no italic inside a block (a colored key word in a title: `group.row` of texts, `align` `baseline`).

Never
- A black caption pill. A transition. Music with a beat. A caption in the bottom 25 %. Cutting inside the other
  person's sentence. Removing breaths until the voices sound chopped.
