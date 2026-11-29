import { describe, expect, it } from "vitest";
import { bigEnough, drawnPath, drawnShape, drawnShapeSource, nextShapeTool } from "./maskTools";

const none = { shift: false, alt: false };

describe("outils de dessin du viewer (masques à la After Effects)", () => {
  it("Maj+Q fait tourner rectangle, ellipse, polygone, étoile, puis revient au rectangle", () => {
    expect(nextShapeTool("select")).toBe("rectangle");
    expect(nextShapeTool("rectangle")).toBe("ellipse");
    expect(nextShapeTool("ellipse")).toBe("polygon");
    expect(nextShapeTool("polygon")).toBe("star");
    expect(nextShapeTool("star")).toBe("rectangle");
  });

  it("un rectangle se tire d'un coin à l'autre, dans tous les sens", () => {
    const drawn = drawnShape("rectangle", { x: 100, y: 50 }, { x: 40, y: 90 }, none);
    expect(drawn.center).toEqual({ x: 70, y: 70 });
    expect(drawn.size).toEqual({ x: 60, y: 40 });
  });

  it("Maj garde des côtés égaux, Alt tire depuis le centre", () => {
    const square = drawnShape(
      "ellipse",
      { x: 0, y: 0 },
      { x: -30, y: 10 },
      { ...none, shift: true },
    );
    expect(square.size).toEqual({ x: 30, y: 30 });
    expect(square.center).toEqual({ x: -15, y: 15 });
    const centered = drawnShape(
      "rectangle",
      { x: 10, y: 10 },
      { x: 30, y: 15 },
      { ...none, alt: true },
    );
    expect(centered.center).toEqual({ x: 10, y: 10 });
    expect(centered.size).toEqual({ x: 40, y: 10 });
  });

  it("polygone et étoile partent du centre, rayon = distance du glisser", () => {
    const star = drawnShape("star", { x: 5, y: 5 }, { x: 8, y: 9 }, none);
    expect(star.center).toEqual({ x: 5, y: 5 });
    expect(star.radius).toBe(5);
  });

  it("un clic sans glisser ne pose rien", () => {
    expect(bigEnough(drawnShape("rectangle", { x: 0, y: 0 }, { x: 1, y: 30 }, none))).toBe(false);
    expect(bigEnough(drawnShape("rectangle", { x: 0, y: 0 }, { x: 10, y: 30 }, none))).toBe(true);
    expect(bigEnough(drawnShape("polygon", { x: 0, y: 0 }, { x: 1, y: 1 }, none))).toBe(false);
  });

  it("le tracé d'un masque rectangle a quatre coins, posé sur le glisser", () => {
    const path = drawnPath(drawnShape("rectangle", { x: 0, y: 0 }, { x: 20, y: 10 }, none));
    expect(path.closed).toBe(true);
    expect(path.points.map((p) => p.position)).toEqual([
      { x: 0, y: 0 },
      { x: 20, y: 0 },
      { x: 20, y: 10 },
      { x: 0, y: 10 },
    ]);
  });

  it("ellipse, polygone et étoile donnent 4, 6 et 10 sommets autour du centre", () => {
    const at = { x: 50, y: -20 };
    const to = { x: 60, y: -20 };
    expect(drawnPath(drawnShape("ellipse", at, to, { ...none, alt: true })).points).toHaveLength(4);
    const hexagon = drawnPath(drawnShape("polygon", at, to, none));
    expect(hexagon.points).toHaveLength(6);
    // Premier sommet en haut, au rayon.
    expect(hexagon.points[0]?.position.x).toBeCloseTo(50);
    expect(hexagon.points[0]?.position.y).toBeCloseTo(-30);
    expect(drawnPath(drawnShape("star", at, to, none)).points).toHaveLength(10);
  });

  it("sans calque à masquer, la forme tirée garde sa géométrie et sa place", () => {
    const drawn = drawnShape("rectangle", { x: -100, y: 0 }, { x: 100, y: 50 }, none);
    const { shape, position } = drawnShapeSource(drawn, { width: 1920, height: 1080 });
    expect(position).toEqual({ x: 0, y: 25 });
    expect(shape.geometry).toMatchObject({
      kind: "rectangle",
      size: { type: "static", value: { x: 200, y: 50 } },
    });
    expect(shape.fill).not.toBeNull();
    const star = drawnShapeSource(drawnShape("star", { x: 0, y: 0 }, { x: 0, y: 100 }, none), {
      width: 1920,
      height: 1080,
    });
    expect(star.shape.geometry).toMatchObject({ kind: "star", points: 5 });
  });
});
