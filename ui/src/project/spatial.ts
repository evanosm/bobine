import type { Tangents } from "../bindings";

/**
 * Tangentes spatiales de la position (0.6) : miroir de `crates/core/src/spatial.rs`, mêmes
 * valeurs de référence dans les deux tests. Le chemin d'une keyframe à la suivante est une
 * Bézier cubique ; l'easing donne la part du CHEMIN parcourue (longueur d'arc), pas le paramètre
 * de la courbe. Sans poignée : la ligne droite d'avant.
 */

export type Point = { x: number; y: number };

/** Une poignée telle qu'elle arrive de Rust (flottant non fini = `null`). */
type RawVec = { x: number | null; y: number | null };
export type RawTangents = { in_handle: RawVec; out_handle: RawVec };

/** Nombre de morceaux de la table des longueurs (même valeur en Rust). */
const SAMPLES = 32;

export type Segment = { p0: Point; p1: Point; p2: Point; p3: Point };

const mix = (a: Point, b: Point, t: number): Point => ({
  x: a.x + (b.x - a.x) * t,
  y: a.y + (b.y - a.y) * t,
});
const length = (v: Point) => Math.hypot(v.x, v.y);
const sub = (a: Point, b: Point): Point => ({ x: a.x - b.x, y: a.y - b.y });

/** Une poignée lue d'un projet : non finie, elle compte pour nulle (comme en Rust). */
function handle(v: RawVec | undefined): Point {
  if (!v || v.x === null || v.y === null || !Number.isFinite(v.x) || !Number.isFinite(v.y)) {
    return { x: 0, y: 0 };
  }
  return { x: v.x, y: v.y };
}

/** Le segment de `a` à `b`, `null` si les deux poignées sont nulles (ligne droite). */
export function segmentOf(
  a: Point,
  aTangents: RawTangents | Tangents | null | undefined,
  b: Point,
  bTangents: RawTangents | Tangents | null | undefined,
): Segment | null {
  const out = handle(aTangents?.out_handle);
  const into = handle(bTangents?.in_handle);
  if (out.x === 0 && out.y === 0 && into.x === 0 && into.y === 0) return null;
  return {
    p0: a,
    p1: { x: a.x + out.x, y: a.y + out.y },
    p2: { x: b.x + into.x, y: b.y + into.y },
    p3: b,
  };
}

/** Point de la courbe au paramètre `u` (0 à 1). */
export function pointAt(s: Segment, u: number): Point {
  const a = mix(s.p0, s.p1, u);
  const b = mix(s.p1, s.p2, u);
  const c = mix(s.p2, s.p3, u);
  return mix(mix(a, b, u), mix(b, c, u), u);
}

function lengths(s: Segment): number[] {
  const table = [0];
  let previous = s.p0;
  for (let i = 1; i <= SAMPLES; i++) {
    const p = pointAt(s, i / SAMPLES);
    table.push((table[i - 1] ?? 0) + length(sub(p, previous)));
    previous = p;
  }
  return table;
}

export function arcLength(s: Segment): number {
  return lengths(s)[SAMPLES] ?? 0;
}

/** Le paramètre `u` où la part `progress` (0 à 1) de la longueur est parcourue. */
export function paramAt(s: Segment, progress: number): number {
  const table = lengths(s);
  const total = table[SAMPLES] ?? 0;
  const clamped = Math.min(1, Math.max(0, progress));
  if (total <= 1e-6) return clamped;
  const target = clamped * total;
  for (let i = 0; i < SAMPLES; i++) {
    const from = table[i] ?? 0;
    const to = table[i + 1] ?? 0;
    if (target <= to) {
      const part = to - from > 1e-9 ? (target - from) / (to - from) : 0;
      return (i + part) / SAMPLES;
    }
  }
  return 1;
}

/** Le premier vecteur non nul, de longueur 1. */
function direction(candidates: Point[]): Point {
  for (const v of candidates) {
    const len = length(v);
    if (len > 1e-6) return { x: v.x / len, y: v.y / len };
  }
  return { x: 0, y: 0 };
}

/** Point atteint quand l'easing vaut `progress` ; hors de [0, 1], dans l'axe du bout. */
export function atProgress(s: Segment, progress: number): Point {
  if (progress >= 0 && progress <= 1) return pointAt(s, paramAt(s, progress));
  const total = arcLength(s);
  if (progress < 0) {
    const dir = direction([sub(s.p0, s.p1), sub(s.p0, s.p2), sub(s.p0, s.p3)]);
    return { x: s.p0.x + dir.x * -progress * total, y: s.p0.y + dir.y * -progress * total };
  }
  const dir = direction([sub(s.p3, s.p2), sub(s.p3, s.p1), sub(s.p3, s.p0)]);
  const k = (progress - 1) * total;
  return { x: s.p3.x + dir.x * k, y: s.p3.y + dir.y * k };
}

/** Position entre deux keyframes quand l'easing vaut `progress` (même calcul que le rendu). */
export function interpolate(
  a: Point,
  aTangents: RawTangents | Tangents | null | undefined,
  b: Point,
  bTangents: RawTangents | Tangents | null | undefined,
  progress: number,
): Point {
  const s = segmentOf(a, aTangents, b, bTangents);
  return s ? atProgress(s, progress) : mix(a, b, progress);
}

/** Longueur du chemin d'une keyframe à la suivante (px), pour la vitesse du graphe. */
export function pathLength(
  a: Point,
  aTangents: RawTangents | Tangents | null | undefined,
  b: Point,
  bTangents: RawTangents | Tangents | null | undefined,
): number {
  const s = segmentOf(a, aTangents, b, bTangents);
  return s ? arcLength(s) : length(sub(b, a));
}
