import { describe, expect, it } from "vitest";
import type { Clip } from "../bindings";
import { hasScaleXy } from "./scaleXy";

const withScaleXy = (scale_xy: unknown) =>
  ({ props: { transform: { scale_xy } } }) as unknown as Clip;

describe("hasScaleXy", () => {
  it("est faux pour une échelle (1, 1) fixe", () => {
    expect(hasScaleXy(withScaleXy({ type: "static", value: { x: 1, y: 1 } }))).toBe(false);
  });
  it("est vrai si la largeur ou la hauteur diffère", () => {
    expect(hasScaleXy(withScaleXy({ type: "static", value: { x: 1, y: 1.5 } }))).toBe(true);
  });
  it("est vrai si une keyframe sort de (1, 1)", () => {
    const keyed = {
      type: "keyframed",
      value: [
        { time: 0, value: { x: 1, y: 1 } },
        { time: 5, value: { x: 2, y: 1 } },
      ],
    };
    expect(hasScaleXy(withScaleXy(keyed))).toBe(true);
  });
  it("est faux quand la propriété manque (ancien projet)", () => {
    expect(hasScaleXy(withScaleXy(undefined))).toBe(false);
  });
});
