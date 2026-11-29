import { describe, expect, it } from "vitest";
import { curveAt, curvePath } from "./curves";

describe("courbes", () => {
  it("une courbe neutre rend son entrée", () => {
    const neutral = [0, 0.25, 0.5, 0.75, 1];
    for (const x of [0, 0.1, 0.33, 0.5, 0.9, 1]) expect(curveAt(neutral, x)).toBeCloseTo(x, 5);
  });

  it("passe par ses points et reste entre 0 et 1", () => {
    const s = [0, 0.18, 0.5, 0.82, 1];
    expect(curveAt(s, 0.25)).toBeCloseTo(0.18, 5);
    expect(curveAt(s, 0.75)).toBeCloseTo(0.82, 5);
    const wild = [0, 1, 0, 1, 0];
    for (let x = 0; x <= 1; x += 0.05) {
      const y = curveAt(wild, x);
      expect(y).toBeGreaterThanOrEqual(0);
      expect(y).toBeLessThanOrEqual(1);
    }
  });

  it("le tracé part du bas à gauche pour une courbe neutre", () => {
    expect(curvePath([0, 0.25, 0.5, 0.75, 1], 100, 50).startsWith("M0.00,50.00")).toBe(true);
  });
});
