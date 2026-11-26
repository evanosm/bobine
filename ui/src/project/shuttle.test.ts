import { describe, expect, it } from "vitest";
import { rateLabel } from "./clipTiming";
import { nextRate, shuttleSpeeds } from "./shuttle";

const SPEEDS = [2, 4, 8];

describe("navette JKL (audit P0-2)", () => {
  it("à l'arrêt, L lit à 1x et J lit à l'envers à 1x", () => {
    expect(nextRate(1, false, 1, SPEEDS)).toBe(1);
    expect(nextRate(1, false, -1, SPEEDS)).toBe(-1);
  });

  it("chaque nouvel appui dans le même sens passe au palier suivant, sans dépasser le dernier", () => {
    expect(nextRate(1, true, 1, SPEEDS)).toBe(2);
    expect(nextRate(2, true, 1, SPEEDS)).toBe(4);
    expect(nextRate(4, true, 1, SPEEDS)).toBe(8);
    expect(nextRate(8, true, 1, SPEEDS)).toBe(8);
    expect(nextRate(-2, true, -1, SPEEDS)).toBe(-4);
  });

  it("l'autre touche pendant la lecture repart à 1x dans l'autre sens", () => {
    expect(nextRate(4, true, -1, SPEEDS)).toBe(-1);
    expect(nextRate(-8, true, 1, SPEEDS)).toBe(1);
  });

  it("lit les paliers du réglage, et retombe sur 2x, 4x, 8x si la valeur est abîmée", () => {
    expect(shuttleSpeeds("1.5,2,4,8")).toEqual([1.5, 2, 4, 8]);
    expect(shuttleSpeeds("n'importe")).toEqual([2, 4, 8]);
    expect(nextRate(1, true, 1, shuttleSpeeds("1.5,2,4,8"))).toBe(1.5);
  });

  it("affiche la vitesse en court, avec la virgule française", () => {
    expect(rateLabel(2, "fr")).toBe("2×");
    expect(rateLabel(-4, "fr")).toBe("−4×");
    expect(rateLabel(0.5, "fr")).toBe("0,5×");
    expect(rateLabel(1.5, "en")).toBe("1.5×");
  });
});
