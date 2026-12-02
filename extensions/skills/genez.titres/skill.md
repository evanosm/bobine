Animated titles like a motion designer: few elements, clear hierarchy, precise timing, one style across the video.
Built on Disney's principles of animation and the motion specs of Material Design and IBM Carbon.

Read first
- `get_sequence_summary` for the size and frame rate, and the existing text clips: reuse their font, size and color
  for the same role.
- `get_outline` only when the titles must land on music (rhythm spans with bpm).

Timing
- Entrance 0.4 to 0.6 s, exit 0.25 to 0.35 s: exits are faster than entrances.
- Reading time: 1 s minimum + 0.3 s per word, on top of the entrance and exit. Never more than 20 characters per
  second on screen (Netflix's limit for subtitles).
- On music: the key word lands on a beat (one beat = 60 / bpm s, in frames), 0 to 2 frames early.

Easing (the soul of the motion)
- Entrance: `bezier` (0.16, 1, 0.3, 1), fast then settles; or `spring` `bounce` 0.3 to 0.4 for a lively title.
- Exit: `ease_in`, or `bezier` (0.3, 0, 0.8, 0.15).
- Pop: overshoot `bezier` (0.34, 1.56, 0.64, 1) on scale 0.9 to 1.0.
- Anticipation for a hero title: a 3 to 5 frame counter-move before the main move (`bezier` 0.36, 0, 0.66, -0.56).
- `linear` only on a slow continuous drift, never on an entrance or an exit.

Movement
- Small moves: slide 20 to 60 sequence pixels, scale from 0.9 or 1.1 to 1.0, opacity 0 to 1. Big moves only for a
  single hero title.
- Nothing starts and stops at the same instant: `SetTextAnimators` by word or letter with a stagger of 0.03 to
  0.08 s, total stagger under 0.5 s (cap long lines).
- Follow-through: a subtitle or underline settles 2 to 6 frames after the main title.
- One direction per video: if titles enter from below, they all do. Exits go the same way or fade.

Hook title (at the start, to grab attention)
- `apply_preset` `title.hook` with `layout.text` (3 to 8 words): Bobine builds a large card (heavy font, white on a
  dark box), places it below the faces or above the captions, and keeps it long enough to read. Do not rebuild it with
  `AddTextClip`; animate it only if the user asks.

Hierarchy and layout
- One main title, at most one subtitle at 60 % of its size, lighter. Inside 5 % margins (title safe = 90 % of the
  frame). In 9:16, keep out of the bottom quarter and the right edge (app buttons).
- Same font, size, color and animation for the same role across the whole video.

Check (once)
- `look_sequence` at 2 frames, `size` 512: mid-entrance and fully on screen. Check readability and margins.

Never
- Three moves on one title (slide + rotate + blur). A different animation for each title. Text on screen shorter
  than its reading time. 3D: a "flip" is `scale_xy` x 1 to 0.05 to 1; say so in one sentence.
