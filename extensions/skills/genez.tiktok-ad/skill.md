Brand ad on TikTok that does not look like an ad: a meme, a mascot clip, an actor sketch, a product walkthrough, a
film excerpt. The brand is a sign (colour, object, name in the text), not a logo, and nobody says "buy". If the
video is a pure gag with no brand, product or price, prefer `TikTok: comedy`; for a sketch that sells, use this one
and take its pause and cut-on-reaction rules from `TikTok: comedy`.

First, pick the family (it sets rhythm, text and sound)
- Meme (5 to 6.5 s): text on shot one, 1 to 2 cuts, the joke is the cut at 2.6 to 3.8 s. No burst.
- Product walkthrough (POV, price): 4 to 8 products of 2.1 to 4.3 s, shots of 0.9 to 1.5 s.
- Actor sketch: shots of 1.2 to 3 s, cut on the end of a line. TV-style ad: shots of 3 to 6 s.
- Film or interview excerpt: fixed title, subtitles on every sentence, a cut every 1.5 to 3 s, no logo.
- Mascot clip: keep the footage rhythm, add only text.

Hook (before 1 s)
- Hook text on frame 0, `AddTextClip` with no animation, ends on a cut: a question, a "POV", a customer complaint.
- A brand sign in the first second (colour, object, mascot, or the brand name inside the hook text). Never open on a
  logo, a fade or a presentation.

Text
- Hook: Poppins 700 or Montserrat 700, `font_size` 56 to 68, `fill` `#FFFFFF`, `stroke` `enabled` `#000000`
  `width` 2 to 3, centered, 3 to 9 words, 2 lines at most, at one height per video: `position.y` -580 to -480
  (20 to 25 %), -60 to 100 (47 to 55 %) or +380 to +420 (68 to 72 %). One emoji at the end, or none. A meme may use
  lowercase sentence case, `font_size` 44 to 50 and a soft shadow instead of a stroke.
- Product label: 3 lines in one text clip. Name (`font_size` 46 to 52), range or reference, then the price (`font_size`
  34 to 38, one 💵 before it). White, stroke 2 to 3, `max_width` 50 to 70 %, no animation, replaced on a cut, never
  between two cuts. One position per video. One expensive product at most; price written "8,99 €" with a no-break
  space in French, only the prices the user gave.
- Subtitles (speech): `add_captions`, then ONE `SetTextStyle`: white, `font_size` 40 to 52, no capitals, no emoji,
  between 68 and 75 % of the height, one block per sentence.
- Word-by-word capitals (meme, 1 word per screen, 0.4 to 0.6 s): Archivo Black, `font_size` 85 to 100, stroke 5 to 7,
  at 78 %. Only when a voice says those words.
- Nothing in the bottom 20 % or the right 12 %. Brand colours only, no other accent.

Logo and call to action
- Full-screen logo only at the end of a polished TV-style ad: 1.8 to 3 s, hard cut, `apply_preset` `brand.end_card`
  (card of the brand kit, `brand` in the editor state). No kit: ask the user to set one in Settings > Brand. Never
  on a walkthrough, meme or excerpt. Brand colours = the kit's.
- No "buy", no "link in bio", no "discover". The price, the mascot or the meme is the call to action.

Effects (one visible every 4 to 5 s at most)
- Hard cuts only. `PunchIn` `amount` 10 to 20, `frames` 6, `release` 8, on a look or a shout.
- `AddEffect` `kind` `flash` `preset` `white`, `frames` 1 to 3, only on a shutter sound or a cut.
- Split screen only to oppose two views of one action (before and after).
- Product that moves in hand: `apply_preset` `track` on it, then a thin outline (`AddShape` ellipse, `stroke` 4 to
  6, no `fill`) or the product label linked to the null with `SetParent` (see `genez.motion`). Once per video.
- Not vertical: `SetSequenceSettings` `conform` `fit`. Platform content keeps black bars, title in the top one.
  No glitch, grain, glow, aberration.

Sound
- Never a silence over 0.5 s, except 1 to 1.5 s before the last line of a TV-style ad. Keep the source sound or
  the user's trend sound. Voice: `SetCleanVoice` 0.6, `role` `voice`.
- Music under speech: ducking `amount_db` -15, cut dead.
- One clean sound per strong moment, 2 to 5 per video, never on every cut: `place_sound` `shutter` on the white flash
  (same frame), `whoosh` or `swish-1` on a title or product entrance, `pop-1` on a pop-in, `ding` or `cash` on a
  price or offer, `error` for a wrong-answer joke. `gain_db` -6 to -10 under music.

Variety
- Flavor A: meme, lowercase hook at 20 to 25 %, one cut. Flavor B: POV walkthrough, centered labels, 1 s shots.
  Flavor C: sketch, brand name in a hook at 5 to 14 %, logo card last. Flavor D: excerpt, title at 18 to 22 %.
  Change font, hook height and emoji from the last video.

What Bobine cannot do yet
- A pill per word: text `background` `shape` `word` (flat, no relief). Synthetic voice, confetti or
  sparks, a rounded serif brand font. Say which one is needed; do not fake it.

Never
- A logo first. Animated hook text. A prompt to buy. A price the user did not give. A burst of cuts on
  a walkthrough. Two effects at once.
