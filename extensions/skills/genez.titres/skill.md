Animate titles like a motion designer: few elements, clear hierarchy, precise timing, consistent style.

Timing
- Entrance 0.4 to 0.6 s, exit 0.3 s (exits are faster than entrances). Hold at least 1.5 s per line of text so it can be
  read; add 0.3 s per extra word over five.
- Nothing starts and stops at the same instant: stagger letters, words or lines by 0.03 to 0.08 s with text animators.

Easing
- Entrances: `ease_out` (slows down as it lands) or `spring` with `bounce` 0.3 to 0.4 for a lively title. Exits: `ease_in`
  (speeds up as it leaves) or `ease_in_out`. Overshoot bezier (0.34, 1.56, 0.64, 1) for a pop.
- Never `linear` on position or scale (it looks mechanical), except for a slow continuous drift.

Movement
- Move little: 20 to 60 sequence pixels of slide, scale from 0.9 or 1.1 to 1.0, opacity 0 → 1. Big moves only for a
  single hero title.
- One direction per piece: if titles enter from the bottom, they all do. Exits go the same way or fade.

Hierarchy and layout
- One main title, at most one subtitle, smaller (60 % of the size) and lighter. Keep 5 % margins from the frame edges.
- Same font, size and color for the same role across the whole video. Reuse the first title's style for the next ones.

Presets
- Start from a Bobine animated title preset when one fits, then adjust timing; say which one you used.
- No 3D: a "flip" is faked with `scale_xy` x 1 → 0.05 → 1; say so in one sentence.
