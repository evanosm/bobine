import { describe, expect, it } from "vitest";
import type { Clip } from "../bindings";
import { clip, project, s, track } from "./fixtures.test-utils";
import { defaultLayout } from "./groups";
import {
  adjacentKeyframe,
  commonEasing,
  copyKeyframes,
  hiddenKeyframes,
  pasteTime,
  scaledOffset,
  staggerOrder,
  staggerStep,
} from "./keyframes";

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

describe("keyframes (0.6-A)", () => {
  const copied = [
    { prop: "scale" as const, offset: 0, value: 1, easing: { type: "linear" as const } },
    { prop: "scale" as const, offset: s(1), value: 2, easing: { type: "linear" as const } },
  ];

  it("pulls a paste near the clip end back so every copied keyframe fits", () => {
    expect(pasteTime(copied, s(4), s(3.5))).toBe(s(3));
    expect(pasteTime(copied, s(4), s(1))).toBe(s(1));
    expect(pasteTime(copied, s(4), -s(1))).toBe(0);
    expect(pasteTime(copied, s(0.5), 0)).toBeNull();
  });

  it("staggers the animated clips in time order, then from the top track down", () => {
    const a = { ...animated(), id: "a" };
    const b = { ...animated(), id: "b", timeline_start: s(0) };
    const c = { ...animated(), id: "c", timeline_start: s(2) };
    const still = clip("still", "m", 0, 4);
    const seq = project([track("v1", "video", [a, still]), track("v2", "video", [b, c])])
      .sequences[0];
    expect(staggerOrder(seq ?? null, ["c", "still", "a", "b"])).toEqual(["b", "a", "c"]);
  });

  it("staggers the children of an auto layout group in layout order (0.6-G)", () => {
    const item = (order: number) => ({
      order,
      width: { mode: "hug" as const, value: 0 },
      height: { mode: "hug" as const, value: 0 },
      absolute: false,
    });
    const child = (id: string, order: number) => {
      const c = { ...animated(), id };
      return { ...c, props: { ...c.props, parent: "g", layout_item: item(order) } };
    };
    const g = {
      ...clip("g", "m", 0, 4),
      source: { type: "group" as const, layout: defaultLayout(), background: null },
    };
    const seq = project([
      track("v1", "video", [child("x", 2)]),
      track("v2", "video", [child("y", 0)]),
      track("v3", "video", [child("z", 1)]),
      track("v4", "video", [g]),
    ]).sequences[0];
    expect(staggerOrder(seq ?? null, ["g"])).toEqual(["y", "z", "x"]);
  });

  it("rounds a stagger step to whole frames, one at least", () => {
    const fps = { num: 30, den: 1 };
    expect(staggerStep(0.1, fps)).toBe(s(3 / 30));
    expect(staggerStep(0, fps)).toBe(s(1 / 30));
  });
});

describe("étirement exact (0.6-A)", () => {
  it("rounds like the Rust core, negative offsets included", () => {
    expect(scaledOffset(10, 3, 2)).toBe(15);
    expect(scaledOffset(-3, 1, 2)).toBe(-1);
    expect(scaledOffset(-1, 1, 2)).toBe(0);
    expect(scaledOffset(-3, 1, 4)).toBe(-1);
    expect(scaledOffset(3_600 * 705_600_000, 45, 30)).toBe(5_400 * 705_600_000);
  });
});
