import { describe, expect, it } from "vitest";
import type { Clip } from "../../bindings";
import { clip, s } from "../../project/fixtures.test-utils";
import { vecAt } from "../../project/motion";
import { autoKeyState, draggedTangents, pathD, pathDots, pathKeys } from "./pathGeometry";

const fps = { num: 30, den: 1 };

function moving(): Clip {
  const c = clip("c", "m", 0, 4);
  c.props.transform.position = {
    type: "keyframed",
    value: [
      { time: 0, value: { x: 0, y: 0 }, easing: { type: "linear" } },
      { time: s(1), value: { x: 300, y: 0 }, easing: { type: "ease_out" } },
      { time: s(2), value: { x: 300, y: 300 }, easing: { type: "linear" } },
    ],
  };
  return c;
}

describe("chemin de mouvement (0.6-A)", () => {
  it("shows no auto-key on a still layer, an empty one between keyframes, a full one on a keyframe", () => {
    expect(autoKeyState(clip("still", "m", 0, 4), 0, fps)).toBeNull();
    expect(autoKeyState(moving(), s(0.5), fps)).toBe("off");
    expect(autoKeyState(moving(), s(1) + 100, fps)).toBe("on");
  });

  it("lists the position keyframes inside the clip", () => {
    expect(pathKeys(moving()).map((k) => k.at)).toEqual([
      { x: 0, y: 0 },
      { x: 300, y: 0 },
      { x: 300, y: 300 },
    ]);
  });

  it("puts one dot per frame, evenly when linear and bunched at the end when braking", () => {
    const dots = pathDots(pathKeys(moving()), fps);
    expect(dots).toHaveLength(29 + 29);
    expect(dots[0]?.x).toBeCloseTo(10);
    const braking = dots.slice(29).map((d) => d.y);
    const firstGap = (braking[1] ?? 0) - (braking[0] ?? 0);
    const lastGap = (braking[28] ?? 0) - (braking[27] ?? 0);
    expect(firstGap).toBeGreaterThan(lastGap);
  });

  it("follows the same curve as the render when the keyframes have tangents", () => {
    const c = moving();
    const anim = c.props.transform.position;
    if (anim.type !== "keyframed") throw new Error("animé");
    const second = anim.value[1];
    if (second) second.tangents = { in_handle: { x: -120, y: 0 }, out_handle: { x: 120, y: 0 } };
    const keys = pathKeys(c);
    expect(pathD(keys, (p) => p)).toContain("C");
    const dots = pathDots(keys, fps);
    // Le n-ième point est la position évaluée à la n-ième image (vecAt, miroir du rendu).
    const at = vecAt(anim, s(10 / 30));
    expect(dots[9]?.x).toBeCloseTo(at.x, 3);
    expect(dots[9]?.y).toBeCloseTo(at.y, 3);
    expect(dots.some((d) => d.x > 300)).toBe(true);
  });

  it("keeps the other tangent in line, or leaves it when the symmetry is broken", () => {
    const current = { in_handle: { x: -50, y: 0 }, out_handle: { x: 100, y: 0 } };
    const smooth = draggedTangents(current, "out", { x: 0, y: 80 }, false);
    expect(smooth.out_handle).toEqual({ x: 0, y: 80 });
    expect(smooth.in_handle.x).toBeCloseTo(0);
    expect(smooth.in_handle.y).toBeCloseTo(-50);
    const broken = draggedTangents(current, "out", { x: 0, y: 80 }, true);
    expect(broken.in_handle).toEqual({ x: -50, y: 0 });
    const fresh = draggedTangents(null, "out", { x: 30, y: 40 }, false);
    expect(fresh.in_handle).toEqual({ x: -30, y: -40 });
  });
});
