import { describe, expect, it } from "vitest";
import { interpolate, pathLength } from "./spatial";

// Segment de référence, le même que `crates/core/src/spatial.rs` : de (0, 0) à (100, 100),
// sortie vers la droite, entrée par le haut.
const a = { x: 0, y: 0 };
const b = { x: 100, y: 100 };
const aT = { in_handle: { x: 0, y: 0 }, out_handle: { x: 60, y: 0 } };
const bT = { in_handle: { x: 0, y: -60 }, out_handle: { x: 0, y: 0 } };

describe("tangentes spatiales", () => {
  it("sans tangentes, le chemin est la ligne droite d'avant", () => {
    const p = interpolate({ x: 10, y: -20 }, null, { x: 110, y: 40 }, null, 1.4);
    expect(p.x).toBeCloseTo(150, 4);
    expect(p.y).toBeCloseTo(64, 4);
  });

  it("donne les mêmes points que le rendu Rust", () => {
    expect(pathLength(a, aT, b, bT)).toBeCloseTo(159.2026, 2);
    const expected: [number, number, number][] = [
      [0, 0, 0],
      [0.25, 39.0766, 6.4932],
      [0.5, 72.5, 27.5],
      [0.8, 95.9199, 68.5159],
      [1, 100, 100],
      [-0.1, -15.9203, 0],
      [1.2, 100, 131.8405],
    ];
    for (const [progress, x, y] of expected) {
      const p = interpolate(a, aT, b, bT, progress);
      expect(p.x).toBeCloseTo(x, 2);
      expect(p.y).toBeCloseTo(y, 2);
    }
  });

  it("une poignée non finie compte pour nulle", () => {
    const bad = { in_handle: { x: null, y: 0 }, out_handle: { x: null, y: 1 } };
    const p = interpolate({ x: 0, y: 0 }, bad, { x: 10, y: 0 }, bad, 0.5);
    expect(p).toEqual({ x: 5, y: 0 });
  });
});
