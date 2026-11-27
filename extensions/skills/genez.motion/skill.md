Motion design with Bobine presets: one `apply_preset` call per idea, keyframes written by hand only when no preset fits.

Presets (`apply_preset`, `preset` + `clips`)
- Entries: `fade_in`, `slide_up_in`, `slide_down_in`, `slide_left_in`, `slide_right_in`, `pop_in`, `zoom_in`, `spin_in`.
  Exits: the same with `_out` (`fade_out`, `slide_up_out`, `slide_down_out`, `slide_left_out`, `slide_right_out`,
  `pop_out`, `zoom_out`, `spin_out`). An entry replaces the entry already there, an exit the exit.
- Emphases, centered on `at_f` (default: playhead): `pulse`, `shake`, `bounce`, `blink`, `wobble`.
- Several clips one after the other: same call, `stagger_f` 2 to 4 frames ("in a cascade"). A group or a null in
  `clips` stands for its children, in layout order.
- Text: `cascade_letters` or `cascade_words` reveal ONE text clip unit by unit ("the title comes in letter by letter").
- Shapes: `draw` draws their outline ("draw the logo"). A decomposed SVG is a null with shapes: give the null. An SVG
  still in one piece must be decomposed by the user first (clip menu, Decompose into layers): say so.
- Camera: `camera.travelling`, `camera.slow_zoom` (whole clip), `camera.impact_zoom`, `camera.shake` (short, at
  `at_f`), `camera.handheld` (whole clip). On a clip ("zoom slowly on the speaker": the speaker's clip) it moves that
  clip; without `clips` it moves the sequence camera, added on top if there is none ("shake the next three cuts":
  `camera.shake` with `at_f` = the three cut frames).
- Groups: `group.button`, `group.tag`, `group.bullets`, `group.lowerThird` turn `clips` into one laid-out group with its
  padding and background ("make it a button"). `group.row` and `group.column` only lay out, with `gap` (sequence
  pixels) and `align` (`start`, `center`, `end`): "these three titles in a centered column, 24 px apart".
- `commands` run first: add a title with `AddTextClip`, then animate it in the same call.

Grammar of 0.6, for what no preset covers (exact fields: `describe_commands`)
- Shapes: `AddShape` (rectangle, ellipse, polygon, star, path), `SetShape`; trim path `trim_start`, `trim_end`.
- Behaviors (continuous motion, no keyframes): `AddBehavior` `spin`, `float`, `wiggle`, `overshoot`.
- Camera: `AddCamera` frames the video tracks below it; `SetCameraLink` sets a layer's depth (parallax) or fixes it to
  the screen.
- Groups: `AddGroup`, `SetAutoLayout`, `SetGroupBackground`, `SetLayoutItem`, `ReorderLayoutItem`, `Ungroup`.
- Effect layers: `AddAdjustmentLayer` (effects on every track below); track effects: `AddTrackEffect`.
- Timing after the fact: `StaggerKeyframes`, `ScaleKeyframes`, `MoveKeyframes`, `SetKeyframeEasing`.

Taste
- Entrances 0.4 to 0.6 s, exits 0.3 s, emphases up to 1 s. One direction per piece. Little movement.
- A camera move per shot at most; `camera.handheld` stays subtle under speech.
- Check a move you are unsure of with `look_sequence` (a few frames across it) before answering.
