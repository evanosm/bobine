import { describe, expect, it } from "vitest";
import type { Clip } from "../bindings";
import { clip, project, s, track } from "./fixtures.test-utils";
import { adjacentKeyframe, commonEasing, copyKeyframes, hiddenKeyframes } from "./keyframes";

/** Clip de 4 s posé à 2 s : échelle animée à 1 s et 3 s, opacité à 3 s. */
function animated(): Clip {
  const c = clip("c", "m", 2, 4);
  c.props.transform.scale = {
    type: "keyframed",
    value: [
      { time: s(1), value: 1, easing: { type: "ease_in_out" } },
      { time: s(3), value: 2, easing: { type: "ease_in_out" } },
    ],
  };
  c.props.opacity = {
    type: "keyframed",
    value: [{ time: s(3), value: 0.5, easing: { type: "linear" } }],
  };
  return c;
}

const sequenceWith = (c: Clip) => {
  const seq = project([track("v1", "video", [c])]).sequences[0];
  if (!seq) throw new Error("séquence");
  return seq;
};

describe("keyframes (V5)", () => {
  it("copies keyframes with times relative to the earliest one", () => {
    const seq = sequenceWith(animated());
    const copied = copyKeyframes(seq, [
      { clip: "c", prop: "opacity", time: s(3) },
      { clip: "c", prop: "scale", time: s(1) },
    ]);
    expect(copied.map((k) => [k.prop, k.offset])).toEqual([
      ["scale", 0],
      ["opacity", s(2)],
    ]);
  });

  it("finds the common easing of a selection, or none when they differ", () => {
    const seq = sequenceWith(animated());
    const scale = [s(1), s(3)].map((time) => ({ clip: "c", prop: "scale" as const, time }));
    expect(commonEasing(seq, scale)).toEqual({ type: "ease_in_out" });
    expect(commonEasing(seq, [...scale, { clip: "c", prop: "opacity", time: s(3) }])).toBeNull();
  });

  it("jumps to the previous and next keyframe of the selected clips", () => {
    const seq = sequenceWith(animated());
    expect(adjacentKeyframe(seq, ["c"], 0, 1)).toBe(3);
    expect(adjacentKeyframe(seq, ["c"], 3, 1)).toBe(5);
    expect(adjacentKeyframe(seq, [], 5, -1)).toBe(3);
    expect(adjacentKeyframe(seq, ["c"], 5, 1)).toBeNull();
  });

  it("tells when a trim hides keyframes past an edge", () => {
    const c = animated();
    expect(hiddenKeyframes(c)).toEqual({ before: false, after: false });
    c.duration = s(2);
    expect(hiddenKeyframes(c)).toEqual({ before: false, after: true });
  });
});
