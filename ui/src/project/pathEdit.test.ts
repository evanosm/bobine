import { describe, expect, it } from "vitest";
import type { Animatable, BezierPath } from "../bindings";
import {
  nearestOnPath,
  removePoint,
  reshapeSteps,
  segmentCount,
  segmentPoint,
  splitSegment,
} from "./pathEdit";
import type { EvaluatedPath } from "./shapes";

const zero = { x: 0, y: 0 };
const corner = (x: number, y: number) => ({
  position: { x, y },
  inHandle: zero,
  outHandle: zero,
});
const square: EvaluatedPath = {
  closed: true,
  points: [corner(0, 0), corner(10, 0), corner(10, 10), corner(0, 10)],
};
/** Un segment courbe : de (0,0) à (10,0), tangentes vers le haut. */
const arc: EvaluatedPath = {
  closed: false,
  points: [
    { position: { x: 0, y: 0 }, inHandle: zero, outHandle: { x: 0, y: -6 } },
    { position: { x: 10, y: 0 }, inHandle: { x: 0, y: -6 }, outHandle: zero },
  ],
};

const bezier = (path: EvaluatedPath, dx = 0): BezierPath => ({
  closed: path.closed,
  points: path.points.map((p) => ({
    position: { x: p.position.x + dx, y: p.position.y },
    in_handle: p.inHandle,
    out_handle: p.outHandle,
  })),
});

describe("sommets d'un tracé (plume d'After Effects)", () => {
  it("un tracé fermé a autant de segments que de points, un tracé ouvert un de moins", () => {
    expect(segmentCount(square)).toBe(4);
    expect(segmentCount(arc)).toBe(1);
  });

  it("ajouter un point sur un segment droit le pose au milieu, en coin", () => {
    const split = splitSegment(square, 1, 0.5);
    expect(split.points).toHaveLength(5);
    expect(split.points[2]).toEqual(corner(10, 5));
    // Les autres sommets ne bougent pas.
    expect(split.points[1]).toEqual(square.points[1]);
  });

  it("ajouter un point sur une courbe ne change pas sa forme", () => {
    const split = splitSegment(arc, 0, 0.3);
    expect(split.points).toHaveLength(3);
    for (const t of [0.1, 0.25, 0.6, 0.9]) {
      const before = segmentPoint(arc, 0, t);
      // t de la courbe d'origine dans l'une des deux moitiés.
      const after =
        t < 0.3 ? segmentPoint(split, 0, t / 0.3) : segmentPoint(split, 1, (t - 0.3) / 0.7);
      expect(after?.x).toBeCloseTo(before?.x ?? 0, 6);
      expect(after?.y).toBeCloseTo(before?.y ?? 0, 6);
    }
  });

  it("le point le plus proche est trouvé sur le bon segment", () => {
    const hit = nearestOnPath(square, { x: 11, y: 7.5 });
    expect(hit?.segment).toBe(1);
    // Paramètre de la courbe (pas une longueur) : le point qu'il désigne est le bon.
    expect(segmentPoint(square, 1, hit?.t ?? 0)?.y).toBeCloseTo(7.5, 0);
    expect(hit?.distance).toBeCloseTo(1, 1);
  });

  it("retirer un point est refusé sous le minimum", () => {
    expect(removePoint(square, 0, 3).points).toHaveLength(3);
    const triangle = removePoint(square, 0, 3);
    expect(removePoint(triangle, 0, 3)).toBe(triangle);
  });

  it("sur un tracé animé, chaque keyframe reçoit le même sommet et garde son easing", () => {
    const anim: Animatable<BezierPath> = {
      type: "keyframed",
      value: [
        { time: 0, value: bezier(square), easing: { type: "linear" } },
        { time: 100, value: bezier(square, 50), easing: { type: "hold" } },
      ],
    };
    const steps = reshapeSteps(anim, (p) => splitSegment(p, 0, 0.5));
    // D'abord la valeur fixe (qui remplace l'animation), puis chaque keyframe.
    expect(steps.map((s) => s.time)).toEqual([null, 0, 100]);
    expect(steps.every((s) => s.path.points.length === 5)).toBe(true);
    expect(steps[2]?.easing).toEqual({ type: "hold" });
    expect(steps[2]?.path.points[1]?.position).toEqual({ x: 55, y: 0 });
  });

  it("un tracé fixe est réécrit en une étape", () => {
    const steps = reshapeSteps({ type: "static", value: bezier(square) }, (p) =>
      removePoint(p, 1, 3),
    );
    expect(steps).toHaveLength(1);
    expect(steps[0]).toMatchObject({ time: null, easing: null });
    expect(steps[0]?.path.points).toHaveLength(3);
  });
});
