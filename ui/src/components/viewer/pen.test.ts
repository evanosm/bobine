import { describe, expect, it } from "vitest";
import type { EvaluatedPath } from "../../project/shapes";
import {
  addCorner,
  centeredPath,
  closesOn,
  constrain45,
  dragHandle,
  layerSpace,
  moveHandle,
  togglePoint,
} from "./pen";

const identity = {
  toScreen: (p: { x: number; y: number }) => p,
  fromScreen: (p: { x: number; y: number }) => p,
};

describe("plume", () => {
  it("Maj contraint un point à la direction à 45° la plus proche", () => {
    const p = constrain45({ x: 0, y: 0 }, { x: 100, y: 10 });
    expect(p.x).toBeCloseTo(100);
    expect(p.y).toBeCloseTo(0);
    const d = constrain45({ x: 0, y: 0 }, { x: 50, y: 60 });
    expect(d.x).toBeCloseTo(d.y);
  });

  it("un clic pose un coin, un glisser tire deux tangentes opposées", () => {
    let points = addCorner([], { x: 0, y: 0 }, false);
    points = addCorner(points, { x: 100, y: 0 }, false);
    expect(points[1]?.outHandle).toEqual({ x: 0, y: 0 });
    points = dragHandle(points, { x: 130, y: 40 }, false);
    expect(points[1]?.outHandle).toEqual({ x: 30, y: 40 });
    expect(points[1]?.inHandle).toEqual({ x: -30, y: -40 });
  });

  it("un clic sur le premier point ferme le tracé, pas avant deux points", () => {
    const one = addCorner([], { x: 0, y: 0 }, false);
    expect(closesOn(one, { x: 1, y: 1 }, identity)).toBe(false);
    const two = addCorner(one, { x: 100, y: 0 }, false);
    expect(closesOn(two, { x: 3, y: -4 }, identity)).toBe(true);
    expect(closesOn(two, { x: 30, y: 0 }, identity)).toBe(false);
  });

  it("une forme dessinée est centrée sur la boîte de ses points", () => {
    const drawn: EvaluatedPath = {
      closed: true,
      points: [
        { position: { x: 100, y: 50 }, inHandle: { x: 0, y: 0 }, outHandle: { x: 5, y: 0 } },
        { position: { x: 300, y: 150 }, inHandle: { x: 0, y: 0 }, outHandle: { x: 0, y: 0 } },
      ],
    };
    const { center, path } = centeredPath(drawn);
    expect(center).toEqual({ x: 200, y: 100 });
    expect(path.points[0]?.position).toEqual({ x: -100, y: -50 });
    expect(path.points[0]?.outHandle).toEqual({ x: 5, y: 0 });
  });

  it("le repère d'un calque tourné revient à son point de départ", () => {
    const space = layerSpace({
      fullBox: { cx: 400, cy: 300, width: 200, height: 100, rotation: 30 },
      base: { width: 1920, height: 1080 },
      fit: 0.5,
    });
    const p = { x: 120, y: -80 };
    const back = space.fromScreen(space.toScreen(p));
    expect(back.x).toBeCloseTo(p.x);
    expect(back.y).toBeCloseTo(p.y);
    // Le centre du calque est le centre du rectangle à l'écran.
    expect(space.toScreen({ x: 0, y: 0 })).toEqual({ x: 400, y: 300 });
  });

  it("tirer une tangente d'un point lisse fait tourner l'autre, Alt les sépare", () => {
    const path: EvaluatedPath = {
      closed: false,
      points: [
        { position: { x: 0, y: 0 }, inHandle: { x: -20, y: 0 }, outHandle: { x: 10, y: 0 } },
      ],
    };
    const smooth = moveHandle(path, 0, "out", { x: 0, y: 10 }, false);
    expect(smooth.points[0]?.inHandle.x).toBeCloseTo(0);
    expect(smooth.points[0]?.inHandle.y).toBeCloseTo(-20);
    const broken = moveHandle(path, 0, "out", { x: 0, y: 10 }, true);
    expect(broken.points[0]?.inHandle).toEqual({ x: -20, y: 0 });
  });

  it("un double-clic rend un coin lisse puis de nouveau coin", () => {
    const path: EvaluatedPath = {
      closed: false,
      points: [
        { position: { x: 0, y: 0 }, inHandle: { x: 0, y: 0 }, outHandle: { x: 0, y: 0 } },
        { position: { x: 60, y: 0 }, inHandle: { x: 0, y: 0 }, outHandle: { x: 0, y: 0 } },
        { position: { x: 120, y: 0 }, inHandle: { x: 0, y: 0 }, outHandle: { x: 0, y: 0 } },
      ],
    };
    const smooth = togglePoint(path, 1);
    expect(smooth.points[1]?.outHandle).toEqual({ x: 20, y: 0 });
    expect(togglePoint(smooth, 1).points[1]?.outHandle).toEqual({ x: 0, y: 0 });
  });
});
