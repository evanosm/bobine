import { describe, expect, it } from "vitest";
import { isSliderKey } from "./slider";

describe("isSliderKey", () => {
  it("les flèches, Début, Fin et Page déplacent un curseur", () => {
    for (const key of ["ArrowLeft", "ArrowUp", "Home", "End", "PageDown"])
      expect(isSliderKey(key)).toBe(true);
  });

  it("Tab et les autres touches ne valident rien : arriver sur un curseur ne crée pas d'étape", () => {
    for (const key of ["Tab", "Shift", "Enter", "a"]) expect(isSliderKey(key)).toBe(false);
  });
});
