import type { KeyframeRef, Sequence } from "../../bindings";
import { sameProp } from "../../project/props";

/**
 * Étirer un bloc de keyframes par ses bords (V5, poignées en 0.6-A). Fonctions PURES, testées.
 * Tout est en flicks de la SÉQUENCE : le pivot n'est plus reconverti depuis des secondes (une
 * erreur d'un flick décalait la keyframe du bord fixe hors de son image).
 */

/** Instant d'une keyframe dans la séquence (flicks), `null` si son clip a disparu. */
function absolute(sequence: Sequence | null, ref: KeyframeRef): number | null {
  const clip = sequence?.tracks.flatMap((t) => t.clips).find((c) => c.id === ref.clip);
  return clip ? clip.timeline_start + ref.time : null;
}

/** Premier et dernier instant de la sélection, `null` s'il n'y a pas d'étendue à étirer. */
export function keyBlock(
  sequence: Sequence | null,
  refs: KeyframeRef[],
): { first: number; last: number } | null {
  const times = refs.map((r) => absolute(sequence, r)).filter((t): t is number => t !== null);
  if (times.length < 2) return null;
  const first = Math.min(...times);
  const last = Math.max(...times);
  return last > first ? { first, last } : null;
}

/**
 * Facteurs permis autour de `pivot` : chaque keyframe reste dans son clip, et deux keyframes
 * choisies d'une même propriété restent à une image d'écart au moins (avant, un resserrement
 * fort les posait au même instant et le moteur refusait tout le geste).
 */
export function scaleBounds(
  sequence: Sequence | null,
  refs: KeyframeRef[],
  pivot: number,
  frame: number,
): [number, number] {
  const clips = sequence?.tracks.flatMap((t) => t.clips) ?? [];
  let low = 0;
  let high = Number.POSITIVE_INFINITY;
  for (const r of refs) {
    const clip = clips.find((c) => c.id === r.clip);
    if (!clip) continue;
    const from = clip.timeline_start + r.time - pivot;
    if (from === 0) continue;
    const a = (clip.timeline_start - pivot) / from;
    const b = (clip.timeline_start + clip.duration - pivot) / from;
    low = Math.max(low, Math.min(a, b));
    high = Math.min(high, Math.max(a, b));
  }
  // Écart minimal entre deux keyframes choisies de la même propriété du même clip.
  for (const r of refs) {
    for (const o of refs) {
      if (o === r || o.clip !== r.clip || !sameProp(o.prop, r.prop) || o.time <= r.time) continue;
      low = Math.max(low, frame / (o.time - r.time));
    }
  }
  return [low, high];
}

const gcd = (a: number, b: number): number => (b === 0 ? a : gcd(b, a % b));

/**
 * Rapport `num / den` qui amène le bord saisi (à `span` du pivot) à `wanted` du pivot. Quand
 * le bord est sur une image, le rapport est fait d'images entières : le bord retombe EXACTEMENT
 * sur une image. Sinon, au millième. `null` si le bord passerait de l'autre côté du pivot.
 */
export function scaleRatio(
  span: number,
  wanted: number,
  frame: number,
): { num: number; den: number } | null {
  if (span === 0 || wanted === 0 || Math.sign(span) !== Math.sign(wanted)) return null;
  const spanFrames = Math.abs(span) / frame;
  if (Math.abs(spanFrames - Math.round(spanFrames)) < 1e-6) {
    const den = Math.round(spanFrames);
    const num = Math.max(1, Math.round(Math.abs(wanted) / frame));
    const d = gcd(num, den);
    return { num: num / d, den: den / d };
  }
  const num = Math.max(1, Math.round((Math.abs(wanted) / Math.abs(span)) * 1000));
  const d = gcd(num, 1000);
  return { num: num / d, den: 1000 / d };
}

/** Le rapport, ramené dans les bornes (un cran au-dessus ou en dessous si l'arrondi les passe). */
export function boundedRatio(
  span: number,
  factor: number,
  bounds: [number, number],
  frame: number,
): { num: number; den: number } | null {
  const ratio = scaleRatio(span, span * factor, frame);
  if (!ratio) return null;
  const value = ratio.num / ratio.den;
  if (value >= bounds[0] - 1e-9 && value <= bounds[1] + 1e-9) return ratio;
  // L'arrondi à l'image a passé une borne : au millième, du côté qui reste dedans.
  const num = value > bounds[1] ? Math.floor(bounds[1] * 1000) : Math.ceil(bounds[0] * 1000);
  if (num < 1) return null;
  const d = gcd(num, 1000);
  return { num: num / d, den: 1000 / d };
}

/** Poignées de bord du bloc : à 9 px au-delà des keyframes extrêmes, prises à 5 px. */
export const BLOCK_EDGE_GAP = 9;
const BLOCK_EDGE_GRAB = 5;

/** Poignée de bord sous `x` (pixels), connaissant les abscisses des keyframes extrêmes. */
export function blockEdgeAt(xFirst: number, xLast: number, x: number): "first" | "last" | null {
  if (Math.abs(x - (xFirst - BLOCK_EDGE_GAP)) <= BLOCK_EDGE_GRAB) return "first";
  if (Math.abs(x - (xLast + BLOCK_EDGE_GAP)) <= BLOCK_EDGE_GRAB) return "last";
  return null;
}
