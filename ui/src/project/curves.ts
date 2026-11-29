/**
 * Courbes (FX-3), côté UI : la forme dessinée par l'éditeur de courbes. Même calcul que
 * `curve_at` de `crates/render/src/effects.wgsl` (Catmull-Rom par 5 points à x = 0, ¼, ½, ¾, 1,
 * bornée à 0..1) : la courbe affichée est celle que le rendu applique.
 */

/** Les quatre courbes, dans l'ordre des clés (`CURVE_KEYS` côté Rust). */
export const CURVE_CHANNELS = ["m", "r", "g", "b"] as const;
export type CurveChannel = (typeof CURVE_CHANNELS)[number];

/** Clé du point `index` (0 à 4) d'une courbe : `m0`, `r3`… */
export const curveKey = (channel: CurveChannel, index: number) => `${channel}${index}`;

/** Sortie de la courbe passant par `points` (5 valeurs) pour l'entrée `x` (0 à 1). */
export function curveAt(points: readonly number[], x: number): number {
  const t = Math.min(Math.max(x, 0), 1) * 4;
  const i = Math.min(Math.floor(t), 3);
  const f = t - i;
  const p1 = points[i] ?? 0;
  const p2 = points[i + 1] ?? 0;
  const p0 = i > 0 ? (points[i - 1] ?? 0) : 2 * p1 - p2;
  const p3 = i < 3 ? (points[Math.min(i + 2, 4)] ?? 0) : 2 * p2 - p1;
  const y =
    0.5 *
    (2 * p1 +
      (p2 - p0) * f +
      (2 * p0 - 5 * p1 + 4 * p2 - p3) * f * f +
      (3 * p1 - p0 - 3 * p2 + p3) * f * f * f);
  return Math.min(Math.max(y, 0), 1);
}

/** Tracé SVG de la courbe dans une boîte `width` × `height` (y vers le bas). */
export function curvePath(points: readonly number[], width: number, height: number): string {
  const steps = 64;
  const parts: string[] = [];
  for (let s = 0; s <= steps; s++) {
    const x = s / steps;
    const y = curveAt(points, x);
    parts.push(`${s === 0 ? "M" : "L"}${(x * width).toFixed(2)},${((1 - y) * height).toFixed(2)}`);
  }
  return parts.join(" ");
}
