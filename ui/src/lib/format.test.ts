import { describe, expect, it } from "vitest";
import { formatNumber, parseNumber } from "./format";

describe("formatNumber", () => {
  it("affiche la virgule décimale en français et le point en anglais", () => {
    expect(formatNumber(12.5, 1, "fr")).toBe("12,5");
    expect(formatNumber(12.5, 1, "en")).toBe("12.5");
  });

  it("garde le nombre de décimales demandé, sans séparateur de milliers", () => {
    expect(formatNumber(-3, 1, "fr")).toBe("-3,0");
    expect(formatNumber(1920, 0, "fr")).toBe("1920");
  });

  it("un nombre affiché se relit à l'identique", () => {
    for (const value of [-12.5, 0, 3840, 0.25])
      expect(parseNumber(formatNumber(value, 2, "fr"))).toBe(value);
  });
});

describe("parseNumber", () => {
  it("accepte la virgule et le point, refuse un champ vide", () => {
    expect(parseNumber("12,5")).toBe(12.5);
    expect(parseNumber(" 12.5 ")).toBe(12.5);
    expect(parseNumber("")).toBeNaN();
  });
});
