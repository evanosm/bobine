---
short_video: vertical
captions: auto
---
Short vertical video (TikTok, Reels, Shorts). Rules measured on about 190 popular TikToks in 10 styles (2026-11-30).
Numbers are starting points, never quotas. A style skill (`TikTok: news`, `TikTok: edits`…) may be active too: its
values win over these when they differ.

First, decide what the video is
- Name the style in one line from the outline and one `look_sequence` of the first frame: talking head, sketch,
  interview or podcast clip, stream clip, news, ad, music edit, vlog. The style decides how much to edit.
- Most popular TikToks are edited far less than expected: 40 to 65 % have NO cut at all. A single take of 5 to 20 s
  stays whole. Never add cuts, zooms or effects to a take that already works; say so instead.

Read, cheapest first
1. `get_outline` of the main media (parts, loud moments, rhythm spans with bpm). 2. `search_transcripts` to locate
one sentence. 3. `get_transcript` on a range only.

Hook (frame 0 to 3 s)
- Something readable on frame 0: the strongest image, the question, or a hook title. No greeting, logo or intro.
- Hook title: 3 to 8 words, `apply_preset` `title.hook` with `layout.text` (Bobine makes the readable card, places it
  and times it; no entry animation). On a split screen, move it to the seam afterwards.
- Speech videos start on the question or the claim, not on a cold quote pasted before the context, unless asked.

Rhythm
- Speech: `get_silences` `min_silence_s` 0.4, `margin_s` 0.08; silences left after the cut stay under 0.5 s
  (measured median 0.42 s). Cut on the first word of the next speaker or idea.
- Comedy: keep the pause before the punchline, 0.35 to 0.7 s. Never trim it.
- Montage on music: cut 0 to 3 frames BEFORE the beat (one beat = 60 / bpm s, in frames), never by ear.
- End on the payoff or the consequence, 1 to 4 s after it at most. No outro, no "follow for more".

Text (the style lives here more than in effects)
- Sober by default: white or black, ONE accent color per video, no glow, no fancy font, no animation on titles.
  Fonts: Montserrat or Poppins (body), Archivo Black or Anton (heavy titles), Bangers only for gaming jokes.
- Vertical bands: keep text between 15 and 75 % of the height and clear of the right 15 % (app buttons). Captions
  sit between 52 and 72 % on a single shot, or just under a facecam panel.
- Captions only when speech carries the video (podcast, news, stream, explainer): `add_captions` on the final cut
  with the `look` of the style (retouch it in `style`), never by hand, never the default black pill, never stacked with a second text block at the same height. A sketch or a music video gets none.
- Size: captions 3 to 5 % of the frame height, hook titles 4 to 7 %, labels 2 to 3 %.
- Brand kit (`brand` in the editor state): its font and colors replace the ones above; `apply_preset` `brand.apply`
  adds its watermark and end card and restyles titles and captions (Bobine places the logo, never import it).

Effects (rare and short)
- At most one strong effect every 20 to 30 s, each 0.2 to 1.2 s, tied to a moment (reveal, punchline, drop).
- Impact zoom: `PunchIn` 8 to 10 % over 0.2 to 0.3 s, then back. Never on every cut.
- Hard cuts only between shots of the same scene. No transition on jump cuts.
- `FreezeFrame` 0.5 to 1 s on a comic reaction, once per video at most.

Format
- An extract (`assemble` in new sequences, or a `cut_list` down to a few minutes) comes out 9:16, reframed on the
  speaker's face and captioned in the style's look by Bobine itself. Pass `captions: false` only if the user wants none.
- Horizontal source to vertical: `SetSequenceSettings` 1080x1920 `conform: fill`, then `apply_preset`
  `layout.reframe` on the clips: it follows the face (whoever speaks when there are several), eyes at 27 %.
- Two sources (facecam + game, two speakers): stack them, top panel 40 to 50 % of the height, edge to edge, no
  border, no rounded corners. Text goes on the seam.

Sound
- Sound effects: `place_sound` (bank: whoosh, swish-1..3, pop-1..3, boom, impact, riser, click, ding, ding-2, bell,
  check, error, shutter, cash, coin, laugh), `at_f` = the moment's frame, the strike lands ON it. Few, tied to a
  moment (entrance, flash, punchline, price), `gain_db` -6 to -10. No file import: only this bank.
- Voice: `SetCleanVoice` 0.6, track `role: "voice"`. Music under speech is rare: if any, ducking `amount_db` -18.

Check
- Your self-review shows your proposal rendered: check that every text is readable, in its band, not on a face,
  and that nothing was added the video did not need.

Never
- Over-edit a good take. Caption a sketch or a music video. Animate a hook title. Two effects at once. A zoom, shake
  or flash on every cut. Words on screen the speaker did not say, except the hook title and labels. A cut that
  changes the meaning of a sentence.
