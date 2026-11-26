import type { Clip, Fade, FadeCurve, Speed, TrackKind } from "../bindings";

/**
 * Vitesse et fondus d'un clip (V4), en SECONDES, pour le dessin et les gestes de la
 * timeline. Miroir des fonctions de `editor_core::speed` et `editor_core::fades` : Rust fait
 * foi (il calcule le rendu et valide chaque commande) ; ces calculs ne servent qu'à afficher
 * et à borner les gestes avant l'envoi. Testés dans `clipTiming.test.ts`.
 */

const FLICKS = 705_600_000;

/** Vitesse du clip (1 = normale). */
export function rateAt(speed: Speed): number {
  return speed.rate ?? 1;
}

/** Média lu (secondes) entre le début du clip et `local`. */
export function speedOffset(speed: Speed, local: number): number {
  return local * rateAt(speed);
}

/** Durée de média couverte par le clip (secondes). */
export function sourceSpan(clip: Clip): number {
  return speedOffset(clip.props.speed ?? { type: "constant", rate: 1 }, clip.duration / FLICKS);
}

/** Instant du média montré à `local` (secondes), comme `Clip::source_time_at`. */
export function sourceTimeAt(clip: Clip, local: number): number {
  const speed = clip.props.speed ?? { type: "constant", rate: 1 };
  return clip.source_in / FLICKS + speedOffset(speed, local);
}

/** Vrai si le clip n'est pas lu à 1×. */
export function isRetimed(clip: Clip): boolean {
  const speed = clip.props.speed;
  return !!speed && rateAt(speed) !== 1;
}

/** Vitesse d'un clip (affichage du badge) : média / durée. */
export function meanRate(clip: Clip): number {
  const duration = clip.duration / FLICKS;
  return duration > 0 ? sourceSpan(clip) / duration : 1;
}

/**
 * Matière disponible (secondes de timeline) avant le début et après la fin du clip, pour
 * borner un trim. `Infinity` : sans limite (image fixe, texte).
 */
export function material(
  clip: Clip,
  mediaDuration: number | null,
): { before: number; after: number } {
  if (mediaDuration == null) {
    return { before: Number.POSITIVE_INFINITY, after: Number.POSITIVE_INFINITY };
  }
  const rate = Math.max(1e-6, rateAt(clip.props.speed ?? { type: "constant", rate: 1 }));
  const sourceIn = clip.source_in / FLICKS;
  const tail = mediaDuration - (sourceIn + sourceSpan(clip));
  return { before: Math.max(0, sourceIn) / rate, after: Math.max(0, tail) / rate };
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
