import { describe, expect, it } from "vitest";
import type { Clip, SpeedPreset } from "../bindings";
import { isRetimed, material, meanRate, sourceSpan, sourceTimeAt } from "./clipTiming";
import { clip, s } from "./fixtures.test-utils";
import { presetOf, SPEED_PRESETS, speedFromHeight, speedHeight } from "./speedCurves";

function withProps(base: Clip, props: Partial<Clip["props"]>): Clip {
  return { ...base, props: { ...base.props, ...props } };
}

const linear = { type: "linear" } as const;

describe("préréglages de courbe de vitesse (miroir de SpeedPreset::shape)", () => {
  it("couvrent les quatre préréglages du moteur, dans l'ordre", () => {
    const ids: SpeedPreset[] = ["ramp_up", "ramp_down", "impact", "slow_middle"];
    expect(SPEED_PRESETS.map((p) => p.id)).toEqual(ids);
  });

  it("vont du début à la fin du clip, dans les vitesses permises", () => {
    for (const p of SPEED_PRESETS) {
      expect(p.shape[0]?.[0]).toBe(0);
      expect(p.shape[p.shape.length - 1]?.[0]).toBe(1000);
      for (const [, rate] of p.shape) {
        expect(rate).toBeGreaterThanOrEqual(0.1);
        expect(rate).toBeLessThanOrEqual(10);
      }
    }
  });

  it("une courbe posée par un préréglage se reconnaît", () => {
    const impact = withProps(clip("c", "m", 0, 4), {
      speed: {
        type: "curve",
        keyframes: [3, 0.3, 0.3, 3].map((value, i) => ({
          time: s(i),
          value,
          easing: { type: "ease_in_out" },
        })),
      },
    });
    expect(presetOf(impact)).toBe("impact");
  });
});

describe("hauteur d'une vitesse dans les tracés", () => {
  it("met 100 % au milieu, 10 % et 1 000 % aux bords, 50 % et 200 % à égale distance", () => {
    expect(speedHeight(1)).toBeCloseTo(0.5);
    expect(speedHeight(0.1)).toBeCloseTo(0);
    expect(speedHeight(10)).toBeCloseTo(1);
    expect(0.5 - speedHeight(0.5)).toBeCloseTo(speedHeight(2) - 0.5);
    expect(speedFromHeight(speedHeight(0.3))).toBeCloseTo(0.3);
  });
});

describe("courbe, arrêt sur image et lecture inverse (miroir de editor_core::speed)", () => {
  it("une rampe droite de 1× à 3× sur 2 s lit 4 s de média", () => {
    const ramp = withProps(clip("c", "m", 0, 2), {
      speed: {
        type: "curve",
        keyframes: [
          { time: s(0), value: 1, easing: linear },
          { time: s(2), value: 3, easing: linear },
        ],
      },
    });
    expect(sourceSpan(ramp)).toBeCloseTo(4);
    expect(sourceTimeAt(ramp, 1)).toBeCloseTo(1.5);
    expect(meanRate(ramp)).toBeCloseTo(2);
    expect(isRetimed(ramp)).toBe(true);
  });

  it("un arrêt sur image montre toujours la même image et s'étire sans limite", () => {
    const still = withProps(
      { ...clip("c", "m", 0, 3), source_in: s(2) },
      { speed: { type: "freeze" } },
    );
    expect(sourceTimeAt(still, 2.5)).toBeCloseTo(2);
    expect(material(still, 10).after).toBe(Number.POSITIVE_INFINITY);
  });

  it("un clip inversé recule depuis la fin de sa matière", () => {
    // Matière 2-4 s, lue à l'envers : `source_in` est sa fin.
    const back = withProps({ ...clip("c", "m", 0, 2), source_in: s(4) }, { reversed: true });
    expect(sourceTimeAt(back, 0)).toBeCloseTo(4);
    expect(sourceTimeAt(back, 1.5)).toBeCloseTo(2.5);
    expect(isRetimed(back)).toBe(true);
    // Avant son début : la fin du média (6 s) ; après sa fin : son début (2 s).
    expect(material(back, 10)).toEqual({ before: 6, after: 2 });
  });
});
