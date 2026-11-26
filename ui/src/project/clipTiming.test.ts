import { describe, expect, it } from "vitest";
import type { Clip } from "../bindings";
import { fadeGain, isRetimed, material, meanRate, sourceSpan, sourceTimeAt } from "./clipTiming";
import { clip, s } from "./fixtures.test-utils";

function withProps(base: Clip, props: Partial<Clip["props"]>): Clip {
  return { ...base, props: { ...base.props, ...props } };
}

describe("vitesse d'un clip (miroir de editor_core::speed)", () => {
  it("à 200 %, une seconde de timeline lit deux secondes de média", () => {
    const fast = withProps(clip("c", "m", 0, 5), { speed: { type: "constant", rate: 2 } });
    expect(sourceSpan(fast)).toBeCloseTo(10);
    expect(sourceTimeAt(fast, 1)).toBeCloseTo(2);
    expect(meanRate(fast)).toBeCloseTo(2);
    expect(isRetimed(fast)).toBe(true);
  });

  it("la matière autour d'un clip dépend de sa vitesse", () => {
    const fast = withProps(
      { ...clip("c", "m", 0, 2), source_in: s(2) },
      { speed: { type: "constant", rate: 2 } },
    );
    // Média 2-6 s sur 10 s : 2 s avant (1 s de timeline à 200 %), 4 s après (2 s).
    expect(material(fast, 10)).toEqual({ before: 1, after: 2 });
  });

  it("un clip normal n'est pas « retimé »", () => {
    expect(isRetimed(clip("c", "m", 0, 1))).toBe(false);
  });
});

describe("courbes de fondu", () => {
  it("la puissance constante vaut −3 dB à mi-fondu", () => {
    expect(20 * Math.log10(fadeGain("constant_power", 0.5))).toBeCloseTo(-3, 0);
  });

  it("toutes partent du silence et arrivent au plein niveau", () => {
    for (const curve of [
      "linear",
      "constant_power",
      "s_curve",
      "exponential",
      "ease_out",
    ] as const) {
      expect(fadeGain(curve, 0)).toBeCloseTo(0);
      expect(fadeGain(curve, 1)).toBeCloseTo(1);
    }
  });
});
