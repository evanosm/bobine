import type { Clip, Fade, FadeCurve, Speed, TrackKind } from "../bindings";
import { ease } from "./easings";

/**
 * Vitesse et fondus d'un clip (V4, E1), en SECONDES, pour le dessin et les gestes de la
 * timeline. Miroir des fonctions de `editor_core::speed` et `editor_core::fades` : Rust fait
 * foi (il calcule le rendu et valide chaque commande, en entiers) ; ces calculs ne servent qu'à
 * afficher et à borner les gestes avant l'envoi. Testés dans `clipTiming.test.ts`.
 */

const FLICKS = 705_600_000;
const MIN_RATE = 0.1;
const MAX_RATE = 10;
/** Pas d'intégration d'un segment adouci, comme `SUBSTEPS` en Rust. */
const SUBSTEPS = 64;

const NORMAL: Speed = { type: "constant", rate: 1 };

/** Point d'une courbe de vitesse, en secondes. */
type RatePoint = { time: number; value: number };

function clampRate(v: number): number {
  return Math.min(MAX_RATE, Math.max(MIN_RATE, v));
}

/** Vitesse à l'instant `local` (secondes), comme `Speed::rate_at` (0 pour un arrêt sur image). */
export function rateAtTime(speed: Speed, local: number): number {
  if (speed.type === "constant") return speed.rate ?? 1;
  if (speed.type === "freeze") return 0;
  const keys = speed.keyframes;
  const first = keys[0];
  if (!first) return 1;
  const t = local * FLICKS;
  if (t <= first.time) return clampRate(first.value ?? 1);
  for (let i = 1; i < keys.length; i++) {
    const a = keys[i - 1];
    const b = keys[i];
    if (!a || !b || t >= b.time) continue;
    const p = (t - a.time) / Math.max(1, b.time - a.time);
    const va = a.value ?? 1;
    return clampRate(va + ((b.value ?? 1) - va) * ease(a.easing, p));
  }
  return clampRate(keys[keys.length - 1]?.value ?? 1);
}

/** Vitesse d'un clip à son début (constante : sa vitesse). */
export function rateAt(speed: Speed): number {
  return rateAtTime(speed, 0);
}

/** Points de la courbe (secondes), comme les morceaux de `Curve::new` en Rust. */
function curvePoints(speed: Extract<Speed, { type: "curve" }>): RatePoint[] {
  const points: RatePoint[] = [];
  const keys = speed.keyframes;
  keys.forEach((a, i) => {
    const b = keys[i + 1];
    const va = a.value ?? 1;
    points.push({ time: a.time / FLICKS, value: clampRate(va) });
    if (!b) return;
    if (a.easing.type === "hold") {
      points.push({ time: b.time / FLICKS, value: clampRate(va) });
      return;
    }
    if (a.easing.type === "linear") return;
    for (let k = 1; k < SUBSTEPS; k++) {
      const p = k / SUBSTEPS;
      const v = va + ((b.value ?? 1) - va) * ease(a.easing, p);
      points.push({ time: (a.time + (b.time - a.time) * p) / FLICKS, value: clampRate(v) });
    }
  });
  return points;
}

/** Aire sous la courbe de sa première keyframe à `t` (secondes, négative avant). */
function curveArea(points: RatePoint[], t: number): number {
  const first = points[0];
  const last = points[points.length - 1];
  if (!first || !last) return t;
  if (t <= first.time) return (t - first.time) * first.value;
  let total = 0;
  for (let i = 1; i < points.length; i++) {
    const a = points[i - 1];
    const b = points[i];
    if (!a || !b) continue;
    const h = b.time - a.time;
    if (t < b.time) {
      const dt = t - a.time;
      const v = h > 0 ? a.value + ((b.value - a.value) * dt) / h : a.value;
      return total + (dt * (a.value + v)) / 2;
    }
    total += (h * (a.value + b.value)) / 2;
  }
  return total + (t - last.time) * last.value;
}

/** Média lu (secondes) entre le début du clip et `local`, dans le sens de lecture. */
export function speedOffset(speed: Speed, local: number): number {
  if (speed.type === "freeze") return 0;
  if (speed.type === "constant") return local * (speed.rate ?? 1);
  const points = curvePoints(speed);
  return curveArea(points, local) - curveArea(points, 0);
}

/** Durée de média couverte par le clip (secondes). */
export function sourceSpan(clip: Clip): number {
  return speedOffset(clip.props.speed ?? NORMAL, clip.duration / FLICKS);
}

/** Instant du média montré à `local` (secondes), comme `Clip::source_time_at`. */
export function sourceTimeAt(clip: Clip, local: number): number {
  const offset = speedOffset(clip.props.speed ?? NORMAL, local);
  const sourceIn = clip.source_in / FLICKS;
  return clip.props.reversed ? Math.max(0, sourceIn - offset) : sourceIn + offset;
}

/** Vrai si le clip n'est pas lu à 1× vers l'avant (vitesse, courbe, arrêt, inverse). */
export function isRetimed(clip: Clip): boolean {
  const speed = clip.props.speed ?? NORMAL;
  return !!clip.props.reversed || speed.type !== "constant" || (speed.rate ?? 1) !== 1;
}

/** Vitesse d'un clip (affichage du badge) : média / durée. */
export function meanRate(clip: Clip): number {
  const duration = clip.duration / FLICKS;
  return duration > 0 ? sourceSpan(clip) / duration : 1;
}

/**
 * Durées (secondes) entre lesquelles un clip peut s'étirer (0.6.5, `StretchClip`) : ses
 * vitesses, multipliées par ancienne / nouvelle durée, restent entre 10 % et 1 000 %.
 */
export function stretchBounds(clip: Clip): [number, number] {
  const duration = clip.duration / FLICKS;
  const speed = clip.props.speed ?? NORMAL;
  if (speed.type === "freeze") return [0, Number.POSITIVE_INFINITY];
  const rates =
    speed.type === "constant" ? [speed.rate ?? 1] : speed.keyframes.map((k) => k.value ?? 1);
  const fastest = Math.max(...rates);
  const slowest = Math.min(...rates);
  return [(duration * fastest) / MAX_RATE, (duration * slowest) / MIN_RATE];
}

/**
 * Matière disponible (secondes de timeline) avant le début et après la fin du clip, pour
 * borner un trim, à la vitesse de ses bords et dans son sens. `Infinity` : sans limite (image
 * fixe, texte, arrêt sur image).
 */
export function material(
  clip: Clip,
  mediaDuration: number | null,
): { before: number; after: number } {
  const speed = clip.props.speed ?? NORMAL;
  if (mediaDuration == null || speed.type === "freeze") {
    return { before: Number.POSITIVE_INFINITY, after: Number.POSITIVE_INFINITY };
  }
  const sourceIn = clip.source_in / FLICKS;
  const span = sourceSpan(clip);
  const reversed = !!clip.props.reversed;
  const start = reversed ? sourceIn - span : sourceIn;
  const end = reversed ? sourceIn : sourceIn + span;
  const head = reversed ? mediaDuration - end : start;
  const tail = reversed ? start : mediaDuration - end;
  const startRate = Math.max(1e-6, rateAtTime(speed, 0));
  const endRate = Math.max(1e-6, rateAtTime(speed, clip.duration / FLICKS));
  return { before: Math.max(0, head) / startRate, after: Math.max(0, tail) / endRate };
}

/** Gain d'un fondu entrant à la progression `x` (0 à 1), comme `FadeCurve::gain`. */
export function fadeGain(curve: FadeCurve, x: number): number {
  const v = Math.min(1, Math.max(0, x));
  switch (curve) {
    case "linear":
      return v;
    case "constant_power":
      return Math.sin((v * Math.PI) / 2);
    case "s_curve":
      return v * v * (3 - 2 * v);
    case "exponential":
      return v <= 0 ? 0 : 10 ** (-3 * (1 - v));
    case "ease_out":
      return 1 - (1 - v) * (1 - v);
  }
}

/** Courbe par défaut d'un fondu selon la piste (knowledge/12, V4). */
export function defaultFadeCurve(kind: TrackKind): FadeCurve {
  return kind === "audio" ? "constant_power" : "s_curve";
}

/** Courbes proposées au clic droit sur une poignée de fondu, selon la piste. */
export function fadeCurvesFor(kind: TrackKind): FadeCurve[] {
  return kind === "audio"
    ? ["linear", "constant_power", "s_curve", "exponential"]
    : ["linear", "s_curve", "ease_out"];
}

/** Durées (secondes) des fondus d'un clip. */
export function fadeSeconds(clip: Clip): { fadeIn: number; fadeOut: number } {
  const len = (f: Fade | null | undefined) => (f ? f.duration / FLICKS : 0);
  return { fadeIn: len(clip.props.fade_in), fadeOut: len(clip.props.fade_out) };
}

/** Vitesse en libellé court : « 2× », « −4× », « 0,5× » (navette, pastille des clips). */
export function rateLabel(rate: number, locale: string): string {
  const value = Math.abs(rate).toLocaleString(locale, { maximumFractionDigits: 2 });
  return `${rate < 0 ? "−" : ""}${value}×`;
}
