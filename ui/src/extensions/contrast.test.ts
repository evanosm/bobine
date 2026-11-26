import { describe, expect, it } from "vitest";
import { ratioOf } from "./contrast";

describe("contraste WCAG", () => {
  it("vaut 21 pour du noir sur du blanc et 1 pour deux couleurs identiques", () => {
    expect(ratioOf([0, 0, 0], [255, 255, 255])).toBeCloseTo(21, 1);
    expect(ratioOf([120, 40, 60], [120, 40, 60])).toBeCloseTo(1, 5);
  });

  it("place un gris moyen sur blanc sous le seuil AA du texte", () => {
    // #949494 sur blanc : environ 3:1, refusé pour du texte courant (4,5:1).
    expect(ratioOf([148, 148, 148], [255, 255, 255])).toBeLessThan(4.5);
  });
});
