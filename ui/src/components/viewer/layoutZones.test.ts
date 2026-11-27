import { describe, expect, it } from "vitest";
import {
  draggedValue,
  groupZones,
  insertionIndex,
  insertionLine,
  oppositeSide,
} from "./layoutZones";

const box = { x: 100, y: 100, width: 400, height: 120 };
const padding = { top: 20, right: 40, bottom: 20, left: 40 };
// Trois enfants en ligne, 20 px d'écart, à l'échelle 1.
const children = [
  { x: 140, y: 120, width: 80, height: 80 },
  { x: 240, y: 120, width: 100, height: 80 },
  { x: 360, y: 120, width: 100, height: 80 },
];

describe("zones d'écart et de marges d'un groupe", () => {
  it("donnent une bande par marge et une zone entre deux enfants voisins", () => {
    const zones = groupZones(box, padding, children, true, 1);
    expect(zones.filter((z) => z.kind === "padding")).toHaveLength(4);
    const gaps = zones.filter((z) => z.kind === "gap");
    expect(gaps).toHaveLength(2);
    expect(gaps[0]?.rect).toEqual({ x: 220, y: 120, width: 20, height: 80 });
  });

  it("gardent une marge nulle attrapable", () => {
    const zones = groupZones(box, { top: 0, right: 0, bottom: 0, left: 0 }, [], true, 1);
    expect(zones.every((z) => z.rect.width >= 6 && z.rect.height >= 6)).toBe(true);
  });

  it("ne mettent pas d'écart entre deux lignes d'un retour à la ligne", () => {
    const wrapped = [
      { x: 140, y: 120, width: 300, height: 30 },
      { x: 140, y: 160, width: 100, height: 30 },
    ];
    expect(groupZones(box, padding, wrapped, true, 1).filter((z) => z.kind === "gap")).toEqual([]);
  });

  it("traduisent un glissement vers l'intérieur en marge plus grande, au pixel de séquence", () => {
    const [top, bottom] = groupZones(box, padding, children, true, 0.5);
    if (!top || !bottom) throw new Error("zones");
    expect(draggedValue(top, 20, 0, 10, true, 0.5)).toBe(40);
    expect(draggedValue(bottom, 20, 0, 10, true, 0.5)).toBe(0);
    expect(oppositeSide("left")).toBe("right");
  });

  it("placent l'enfant glissé avant le premier voisin dont le centre dépasse le pointeur", () => {
    const others = [children[0], children[2]].filter((r) => r !== undefined);
    expect(insertionIndex(others, { x: 100, y: 0 }, true)).toBe(0);
    expect(insertionIndex(others, { x: 300, y: 0 }, true)).toBe(1);
    expect(insertionIndex(others, { x: 900, y: 0 }, true)).toBe(2);
    expect(insertionLine(others, 1, true)?.x).toBeCloseTo((220 + 360) / 2 - 1);
  });
});
