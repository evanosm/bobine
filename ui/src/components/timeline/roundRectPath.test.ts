import { describe, expect, it } from "vitest";
import { roundRectPath, safeRadius } from "./roundRectPath";

/** Un faux contexte qui lève comme le vrai sur un rayon négatif. */
function fakeContext() {
  const calls: number[][] = [];
  const ctx = {
    roundRect(x: number, y: number, w: number, h: number, r: number) {
      if (r < 0) throw new RangeError(`Radius value ${r} is negative.`);
      calls.push([x, y, w, h, r]);
    },
  } as unknown as CanvasRenderingContext2D;
  return { ctx, calls };
}

describe("rectangle arrondi de la timeline", () => {
  it("un clip si étroit que sa largeur devient négative au dézoom ne lève pas et ne dessine rien", () => {
    const { ctx, calls } = fakeContext();
    // Clip de 0,5 px dont on retire 1,5 px de marge : largeur -1, rayon qui serait -0,5.
    expect(() => roundRectPath(ctx, 10, 2, 0.5 - 1.5, 20, 8)).not.toThrow();
    expect(calls).toEqual([]);
  });

  it("le rayon reste entre zéro et la moitié du plus petit côté", () => {
    expect(safeRadius(8, 4, 20)).toBe(2);
    expect(safeRadius(8, 40, 6)).toBe(3);
    expect(safeRadius(-0.007, 10, 10)).toBe(0);
    expect(safeRadius(Number.NaN, 10, 10)).toBe(0);
  });

  it("un clip assez large est dessiné avec son rayon", () => {
    const { ctx, calls } = fakeContext();
    expect(roundRectPath(ctx, 0, 0, 100, 20, 8)).toBe(true);
    expect(calls).toEqual([[0, 0, 100, 20, 8]]);
  });
});
