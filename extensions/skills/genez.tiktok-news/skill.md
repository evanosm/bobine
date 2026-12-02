---
captions: news
---
TikTok news video: the text does the work (what, who, where, when, where the image comes from), the cut is plain.
Adds to the general TikTok skill; values here win. For a filmed interview or podcast excerpt, prefer `TikTok: podcast clip`.

Hook
- A title card on frame 0, over the strongest image: the fact in one full sentence, 7 to 16 words, 2 to 4 lines,
  sentence case, with a final period, no emoji. No greeting, no logo animation.
- `apply_preset` `title.hook` (`layout.text`, `duration_s`) at 0, no keyframes (hard in). It stays until the first content cut (3.6 to 8 s), then leaves ON a
  cut, never a fade.
- Fact first, context after. Do not open on a quote pasted before its context.

Rhythm
- First decide the family: voice-over on footage, presenter plus inserts, interview, single shot. Single shot: do not
  cut, add only title, labels, captions.
- Voice-over: one image per clause, 1.5 to 4 s each, 1.3 to 3 cuts per 10 s. Cut DURING the speech, on the clause.
  No shot over 6 s without a change of framing.
- Presenter: back to the presenter at least every 25 to 30 s. A 16:9 presenter or interview shot in the 9:16
  sequence: `apply_preset` `layout.reframe` (follows the face, eyes at 27 %), never a centered crop.
- Two images face to face (opening): `apply_preset` `layout.stack2`, `gap` 12 (white divider), title on the seam.
- Blur a face (a minor, a bystander) or a number plate that moves: `apply_preset` `track` on it, then the blur recipe
  of `genez.motion` (mosaic on an effect layer, rectangle mask drawn by the user, linked to the null with
  `SetMaskParent`). Several faces: one `track` each. Tell the user where a track stopped.
- Keep voice pauses 0.3 to 0.7 s, none over 1 s. End 1 to 4 s after the last fact: no conclusion, no opinion.

Text
- Title card: Montserrat 700 or Poppins 600, size 2.5 to 3.5 % of the height (48 to 67 px), white text, ONE
  accent box (`#E0303F` red, `#FFCC00` yellow with black text, or white with black text), `background` shape `box`,
  `corner_radius` 16 to 24, `max_width` 55 to 85 % of the width, centered at 44 to 60 % from the top. No stroke, no
  glow. Y in `position` = (percent - 50) x 19.2 on a 1920 frame.
- Caption: `add_captions` with ONE flavor. Konbini: `look` `news` (white bold on a black box per block, upcoming
  words gray). Brut, franceinfo: `look` `soft` with `style` `font` Montserrat, `weight` 700, `size` 2.6. Choose ONE
  height per video with `style` `y`: 46, 63 or 70. Blocks of 3 to 6 words, 2 lines. Keep clear of the right 15 %.
- Name label: name in bold, role below in light, 1.2 to 1.5 % size, black on white box, left at x 5 to 10 %, y 55 to
  60 %, the first time a person speaks, 2 to 8 s. Once per person.
- Place and date label: two tiny lines top left, "City, Country / date", 1 to 1.3 % size, white with soft shadow, y
  15 to 17 %, 3 to 4 s when a named place appears. Add it for every named place.
- Key figure or year: its own text (condensed caps, Archivo Black or Anton, black on a white box), y 17 to 21 %, 2 to 4
  s. Not in the caption.

Sources
- A tweet, post, page or article is shown as a screenshot at 85 to 92 % of the width, rounded corners (`SetCrop`
  `radius`), dark background, 4 to 6 s, caption on top. Credit for borrowed images: tiny, top
  left, y 15 %.
- Never invent a source or screenshot: if missing, say so.

Effects
- Almost none. At most one visible effect per 10 to 15 s: slow zoom (`SetKeyframe` on `scale`, 1.0 to 1.08 over 3 to
  5 s) on a still or a screenshot. Hard cuts only.
- Sound: voice first (`SetCleanVoice` 0.6, track `role: "voice"`). No music, or a drone without percussion 15 to 20 dB
  under the voice (`amount_db` -18). An archive or quoted clip plays with no music.

Sensitive words
- Scan the captions for sensitive words (violence, terrorism, sex, drugs, suicide). Platforms demote them, so news
  accounts write "terr0risme", "s*xe". Do NOT change them yourself: list each word with its caption and ask.

Variety
- A: red box, captions at mid-height. B: white box, captions at 60
  to 67 %. C: yellow accent for a science topic. D: single shot, labels only. Vary font,
  accent and caption height from one video to the next.
- Brand kit (`brand` in the editor state): its font, text color and accent replace the variety above, the same on
  every clip of the account. Last step: `apply_preset` `brand.apply` (logo watermark, end card, titles and captions
  restyled; Bobine places the logo). No `brand`: no logo, do not ask for one.

What Bobine cannot do yet
- Box hugging each line: text `background` `shape` `line` (`corner_radius`). No map, no
  translation of foreign speech. Say it, do not fake it with extra clips.

Never
- Animate a title. Full capitals in the title card. Word-by-word captions. Impact zoom, shake or glow on a serious
  subject. An unblurred minor (ask the user). A logo in the middle. An emoji in a title.
