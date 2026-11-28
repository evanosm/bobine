import { describe, expect, it } from "vitest";
import { sharedChoice, sharedValue } from "./mixedValues";

describe("valeurs mêlées d'une sélection multiple", () => {
  it("la même valeur partout s'affiche telle quelle", () => {
    expect(sharedValue([50, 50, 50.00001])).toEqual({ value: 50, mixed: false });
  });

  it("des valeurs différentes sont mêlées, sans valeur affichée", () => {
    expect(sharedValue([50, 80])).toEqual({ value: null, mixed: true });
  });

  it("une valeur encore inconnue n'est pas « mêlée » : le champ attend", () => {
    expect(sharedValue([50, null])).toEqual({ value: null, mixed: false });
    expect(sharedValue([])).toEqual({ value: null, mixed: false });
  });

  it("un choix (fondus, vitesse) commun ou rien", () => {
    expect(sharedChoice(["2×", "2×"])).toBe("2×");
    expect(sharedChoice(["2×", "1×"])).toBeNull();
    expect(sharedChoice([])).toBeNull();
  });
});
