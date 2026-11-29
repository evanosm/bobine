import type { Animatable, BezierPath, BezierPath_Serialize, Easing } from "../bindings";
import type { Point } from "./motion";
import { type EvaluatedPath, evaluatedPath, type PathPoint, toBezierPath } from "./shapes";

/**
 * Édition des sommets d'un tracé (masque ou forme libre), à la plume d'After Effects : ajouter un
 * sommet sur un segment (le tracé ne bouge pas), en retirer un, et changer la PORTÉE d'une telle
 * modification sur un tracé animé (toutes les keyframes gardent le même nombre de points). Pur,
 * testé dans `pathEdit.test.ts`.
 */

const ZERO: Point = { x: 0, y: 0 };
const add = (a: Point, b: Point): Point => ({ x: a.x + b.x, y: a.y + b.y });
const sub = (a: Point, b: Point): Point => ({ x: a.x - b.x, y: a.y - b.y });
const mix = (a: Point, b: Point, t: number): Point => ({
  x: a.x + (b.x - a.x) * t,
  y: a.y + (b.y - a.y) * t,
});

/** Nombre de segments : n pour un tracé fermé, n − 1 pour un tracé ouvert. */
export function segmentCount(path: EvaluatedPath): number {
  const n = path.points.length;
  if (n < 2) return 0;
  return path.closed ? n : n - 1;
}

/** Les quatre points de contrôle (absolus) du segment `i`. */
function controls(path: EvaluatedPath, i: number): [Point, Point, Point, Point] | null {
  const n = path.points.length;
  const a = path.points[i];
  const b = path.points[(i + 1) % n];
  if (!a || !b) return null;
  return [a.position, add(a.position, a.outHandle), add(b.position, b.inHandle), b.position];
}

/** Point du segment `i` au paramètre `t` (0 à 1). */
export function segmentPoint(path: EvaluatedPath, i: number, t: number): Point | null {
  const c = controls(path, i);
  if (!c) return null;
  const [p0, p1, p2, p3] = c;
  const u = 1 - t;
  return {
    x: u * u * u * p0.x + 3 * u * u * t * p1.x + 3 * u * t * t * p2.x + t * t * t * p3.x,
    y: u * u * u * p0.y + 3 * u * u * t * p1.y + 3 * u * t * t * p2.y + t * t * t * p3.y,
  };
}

/** Pas d'échantillonnage d'un segment pour trouver le point le plus proche. */
const SAMPLES = 48;

/**
 * Le point du tracé le plus proche de `at`, distances mesurées APRÈS `toScreen` (pixels d'écran :
 * un calque mis à l'échelle garde la même tolérance au pointeur). `null` sans segment.
 */
export function nearestOnPath(
  path: EvaluatedPath,
  at: Point,
  toScreen: (p: Point) => Point = (p) => p,
): { segment: number; t: number; distance: number } | null {
  let best: { segment: number; t: number; distance: number } | null = null;
  for (let i = 0; i < segmentCount(path); i++) {
    for (let k = 0; k <= SAMPLES; k++) {
      const t = k / SAMPLES;
      const p = segmentPoint(path, i, t);
      if (!p) continue;
      const s = toScreen(p);
      const distance = Math.hypot(s.x - at.x, s.y - at.y);
      if (!best || distance < best.distance) best = { segment: i, t, distance };
    }
  }
  return best;
}

/**
 * Ajoute un sommet sur le segment `i` au paramètre `t` (découpe de de Casteljau) : le tracé
 * garde exactement sa forme. Le nouveau sommet est lisse si le segment est courbe.
 */
export function splitSegment(path: EvaluatedPath, i: number, t: number): EvaluatedPath {
  const c = controls(path, i);
  if (!c || i < 0 || i >= segmentCount(path)) return path;
  const [p0, p1, p2, p3] = c;
  const p01 = mix(p0, p1, t);
  const p12 = mix(p1, p2, t);
  const p23 = mix(p2, p3, t);
  const p012 = mix(p01, p12, t);
  const p123 = mix(p12, p23, t);
  const mid = mix(p012, p123, t);
  const n = path.points.length;
  const next = (i + 1) % n;
  const inserted: PathPoint = {
    position: mid,
    inHandle: sub(p012, mid),
    outHandle: sub(p123, mid),
  };
  // Un segment droit (tangentes nulles) reste droit : sommet en coin, sans tangentes.
  const straight = isZero(path.points[i]?.outHandle) && isZero(path.points[next]?.inHandle);
  const points = path.points.map((p, k) => {
    if (straight) return p;
    if (k === i) return { ...p, outHandle: sub(p01, p0) };
    if (k === next) return { ...p, inHandle: sub(p23, p3) };
    return p;
  });
  points.splice(i + 1, 0, straight ? { position: mid, inHandle: ZERO, outHandle: ZERO } : inserted);
  return { ...path, points };
}

function isZero(p: Point | undefined): boolean {
  return !p || Math.hypot(p.x, p.y) < 1e-9;
}

/** Retire le sommet `index` ; refusé (tracé inchangé) sous `min` points. */
export function removePoint(path: EvaluatedPath, index: number, min: number): EvaluatedPath {
  if (path.points.length <= min || index < 0 || index >= path.points.length) return path;
  return { ...path, points: path.points.filter((_, i) => i !== index) };
}

/** Une étape d'un tracé réécrit : valeur fixe (`time` null) ou keyframe. */
export type PathStep = { path: BezierPath_Serialize; time: number | null; easing: Easing | null };

/**
 * Réécrit TOUT un tracé, animé ou non, par `edit` (ajouter ou retirer un sommet change le nombre
 * de points de chaque keyframe à la fois, comme After Effects). Les étapes s'appliquent dans
 * l'ordre en une transaction : d'abord la valeur fixe (qui remplace l'animation), puis chaque
 * keyframe avec son easing ; la première keyframe reconvertit le tracé en animation.
 */
export function reshapeSteps(
  anim: Animatable<BezierPath>,
  edit: (path: EvaluatedPath) => EvaluatedPath,
): PathStep[] {
  if (anim.type === "static") {
    return [{ path: toBezierPath(edit(evaluatedPath(anim.value))), time: null, easing: null }];
  }
  const keys = anim.value.map((k) => ({
    path: toBezierPath(edit(evaluatedPath(k.value))),
    time: k.time,
    easing: k.easing,
  }));
  const first = keys[0];
  if (!first) return [];
  return [{ path: first.path, time: null, easing: null }, ...keys];
}
