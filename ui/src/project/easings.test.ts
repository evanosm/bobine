import { describe, expect, it } from "vitest";
import {
  ALL_PRESETS,
  bezierFromInfluence,
  defaultEasing,
  ease,
  easeSlope,
  easingName,
  influenceOf,
  keyShape,
  MAIN_PRESETS,
  parseLibrary,
  serializeLibrary,
  spring,
  withIntensity,
} from "./easings";

describe("easings", () => {
  it("evaluates a spring exactly like the Rust core", () => {
    // Mêmes valeurs que `spring_values_match_the_typescript_preview` (animation.rs).
    expect(spring(0, 0.25)).toBeCloseTo(0.8646, 3);
    expect(spring(0.5, 0.25)).toBeCloseTo(1.1211, 3);
    expect(spring(0.8, 0.5)).toBeCloseTo(1.0337, 3);
  });

  it("measures the speed of a curve exactly like the Rust core", () => {
    // Mêmes valeurs que `speed_slope_values_match_the_typescript_graph` (animation.rs).
    expect(easeSlope({ type: "linear" }, 0.5)).toBeCloseTo(1, 3);
    expect(easeSlope({ type: "ease_in_out" }, 0.5)).toBeCloseTo(1.7241, 3);
    expect(easeSlope({ type: "ease_in" }, 0.25)).toBeCloseTo(0.6746, 3);
    expect(easeSlope({ type: "spring", bounce: 0.5 }, 0.5)).toBeCloseTo(-0.1349, 3);
    expect(easeSlope({ type: "hold" }, 0.5)).toBe(0);
  });

  it("rebuilds the same curve from its influence handles", () => {
    const backOut = { type: "bezier", x1: 0.34, y1: 1.56, x2: 0.64, y2: 1 } as const;
    const i = influenceOf(backOut);
    expect(i?.outInfluence).toBeCloseTo(0.34, 6);
    expect(i?.outSlope).toBeCloseTo(1.56 / 0.34, 4);
    expect(i?.inInfluence).toBeCloseTo(0.36, 6);
    expect(i?.inSlope).toBeCloseTo(0, 6);
    const back = i ? bezierFromInfluence(i) : null;
    expect(back).toMatchObject({ type: "bezier" });
    if (back?.type === "bezier") {
      expect(back.x1).toBeCloseTo(0.34, 5);
      expect(back.y1).toBeCloseTo(1.56, 5);
      expect(back.x2).toBeCloseTo(0.64, 5);
      expect(back.y2).toBeCloseTo(1, 5);
    }
    expect(influenceOf({ type: "hold" })).toBeNull();
  });

  it("starts every preset at 0 and ends it at 1, except hold", () => {
    for (const p of ALL_PRESETS) {
      if (p.easing.type === "hold") continue;
      expect(ease(p.easing, 0), p.id).toBeCloseTo(0, 3);
      expect(ease(p.easing, 1), p.id).toBeCloseTo(1, 3);
    }
  });

  it("offers the eight thumbnails of the brief", () => {
    expect(MAIN_PRESETS.map((p) => p.id)).toEqual([
      "linear",
      "smooth",
      "slowStart",
      "brake",
      "fastStop",
      "overshoot",
      "anticipation",
      "hold",
    ]);
  });

  it("goes past the target with overshoot and below the start with anticipation", () => {
    const overshoot = MAIN_PRESETS.find((p) => p.id === "overshoot")?.easing;
    const anticipation = MAIN_PRESETS.find((p) => p.id === "anticipation")?.easing;
    if (!overshoot || !anticipation) throw new Error("préréglages");
    expect(Math.max(...[0.5, 0.6, 0.7].map((t) => ease(overshoot, t)))).toBeGreaterThan(1);
    expect(Math.min(...[0.2, 0.3, 0.4].map((t) => ease(anticipation, t)))).toBeLessThan(0);
  });

  it("turns any curve into linear at intensity 0 and keeps it at 1", () => {
    const overshoot = { type: "bezier", x1: 0.34, y1: 1.56, x2: 0.64, y2: 1 } as const;
    expect(withIntensity(overshoot, 1)).toEqual(overshoot);
    const flat = withIntensity(overshoot, 0);
    for (const t of [0.2, 0.5, 0.8]) expect(ease(flat, t)).toBeCloseTo(t, 2);
    expect(withIntensity({ type: "spring", bounce: 0.8 }, 0.5)).toEqual({
      type: "spring",
      bounce: 0.4,
    });
  });

  it("names a curve by its preset, whatever its form", () => {
    expect(easingName({ type: "ease_in_out" })).toBe("smooth");
    expect(easingName({ type: "bezier", x1: 0.42, y1: 0, x2: 0.58, y2: 1 })).toBe("smooth");
    expect(easingName({ type: "bezier", x1: 0.1, y1: 0.2, x2: 0.3, y2: 0.4 })).toBe("custom");
  });

  it("draws linear as a diamond, eased as a circle and hold as a square", () => {
    expect(keyShape({ type: "linear" })).toBe("diamond");
    expect(keyShape({ type: "spring", bounce: 0.4 })).toBe("circle");
    expect(keyShape({ type: "hold" })).toBe("square");
  });

  it("eases new visual keyframes and keeps volume linear", () => {
    expect(defaultEasing("position")).toEqual({ type: "ease_in_out" });
    expect(defaultEasing("volume_db")).toEqual({ type: "linear" });
  });

  it("reads back a saved library and drops invalid entries", () => {
    const text = serializeLibrary([
      { name: "Mon rebond", easing: { type: "spring", bounce: 0.3 } },
    ]);
    expect(parseLibrary(JSON.parse(text))).toEqual([
      { name: "Mon rebond", easing: { type: "spring", bounce: 0.3 } },
    ]);
    expect(
      parseLibrary({
        easings: [
          { name: "", easing: { type: "linear" } },
          { name: "x hors borne", easing: { type: "bezier", x1: 2, y1: 0, x2: 0, y2: 1 } },
          "n'importe quoi",
        ],
      }),
    ).toEqual([]);
  });
});
