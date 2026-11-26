import { describe, expect, it } from "vitest";
import { easeToward } from "./eased";

describe("easeToward", () => {
  it("se rapproche de la cible sans la dépasser", () => {
    let v = 0;
    for (let i = 0; i < 5; i++) {
      const next = easeToward(v, 1, 16, 120);
      expect(next).toBeGreaterThan(v);
      expect(next).toBeLessThanOrEqual(1);
      v = next;
    }
  });
  it("atteint exactement la cible après quelques centaines de millisecondes", () => {
    let v = 0;
    for (let i = 0; i < 60; i++) v = easeToward(v, 1, 16, 120);
    expect(v).toBe(1);
  });
  it("est instantanée avec une durée nulle", () => {
    expect(easeToward(0, 5, 16, 0)).toBe(5);
  });
});
