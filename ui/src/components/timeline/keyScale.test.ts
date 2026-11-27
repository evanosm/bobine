import { describe, expect, it } from "vitest";
import { clip, project, s, track } from "../../project/fixtures.test-utils";
import { blockEdgeAt, boundedRatio, keyBlock, scaleBounds, scaleRatio } from "./keyScale";

const frame = s(1 / 30);

function sequence() {
  const a = clip("a", "m", 2, 4);
  const seq = project([track("v1", "video", [a])]).sequences[0];
  if (!seq) throw new Error("séquence");
  return seq;
}
const refs = [
  { clip: "a", prop: "scale" as const, time: s(1) },
  { clip: "a", prop: "scale" as const, time: s(2) },
];

describe("étirer un bloc de keyframes", () => {
  it("measures the block in sequence time", () => {
    expect(keyBlock(sequence(), refs)).toEqual({ first: s(3), last: s(4) });
    expect(keyBlock(sequence(), refs.slice(0, 1))).toBeNull();
  });

  it("keeps two selected keyframes of a property one frame apart", () => {
    const [low, high] = scaleBounds(sequence(), refs, s(3), frame);
    expect(low).toBeCloseTo(1 / 30, 6);
    // Le bord saisi (4 s) peut aller jusqu'à la fin du clip (6 s) : facteur 3.
    expect(high).toBeCloseTo(3, 6);
  });

  it("lands the dragged edge exactly on a frame when the block is made of whole frames", () => {
    // 30 images étirées à 45 : 3/2.
    expect(scaleRatio(s(1), s(1.5), frame)).toEqual({ num: 3, den: 2 });
    expect(scaleRatio(-s(1), -s(0.5), frame)).toEqual({ num: 1, den: 2 });
    expect(scaleRatio(s(1), -s(1), frame)).toBeNull();
  });

  it("falls back to thousandths inside the bounds", () => {
    expect(boundedRatio(s(1) + 7, 1.5, [0, 1.2], frame)).toEqual({ num: 6, den: 5 });
  });

  it("finds the edge handles just outside the outer keyframes", () => {
    expect(blockEdgeAt(100, 200, 91)).toBe("first");
    expect(blockEdgeAt(100, 200, 210)).toBe("last");
    expect(blockEdgeAt(100, 200, 150)).toBeNull();
  });
});
