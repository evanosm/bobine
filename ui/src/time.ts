import type { Flicks, Rational } from "./bindings";

/** 1 seconde = 705 600 000 flicks (voir `editor_core::time`). */
export const FLICKS_PER_SECOND = 705_600_000;

/** Début de la frame `frame` à la cadence `fps`, en flicks (entier exact pour 23,976/25/30/60…). */
export function frameToFlicks(frame: number, fps: Rational): Flicks {
  return Math.round((frame * FLICKS_PER_SECOND * fps.den) / fps.num);
}

/** Frame affichée à `seconds` (la plus proche, pour absorber l'arrondi des stats). */
export function secondsToFrame(seconds: number, fps: Rational): number {
  return Math.round((seconds * fps.num) / fps.den);
}

export function secondsToFlicks(seconds: number): Flicks {
  return Math.round(seconds * FLICKS_PER_SECOND);
}

/**
 * Timecode SMPTE `hh:mm:ss:ff` (heures, minutes, secondes, frames), indépendant de la langue.
 * Le format des logiciels de montage : `00:01:05:26` ne se confond pas avec une durée.
 */
export function formatTimecode(seconds: number, fps: Rational): string {
  const frame = Math.max(0, secondsToFrame(seconds, fps));
  const perSecond = Math.round(fps.num / fps.den);
  const totalSeconds = Math.floor((frame * fps.den) / fps.num);
  const ff = frame - Math.round((totalSeconds * fps.num) / fps.den);
  const hh = Math.floor(totalSeconds / 3600);
  const mm = Math.floor(totalSeconds / 60) % 60;
  const ss = totalSeconds % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(hh)}:${pad(mm)}:${pad(ss)}:${pad(Math.min(ff, perSecond - 1))}`;
}

export function flicksToSeconds(flicks: Flicks): number {
  return flicks / FLICKS_PER_SECOND;
}

/** Instant `seconds` aligné sur la frame la plus proche de la séquence. */
export function snapToFrame(seconds: number, fps: Rational): number {
  return (secondsToFrame(seconds, fps) * fps.den) / fps.num;
}

/** Durée d'une frame en secondes. */
export function frameSeconds(fps: Rational): number {
  return fps.den / fps.num;
}

/** Durée d'une frame en millisecondes (41,708 ms à 23,976 i/s). */
export function frameMs(fps: Rational): number {
  return (1000 * fps.den) / fps.num;
}

/**
 * Nombre d'images d'une boucle d'aperçu de `seconds` à la cadence `fps` : une image par image de
 * séquence, jamais une cadence fixe. Plafonné à `max` (coût de rendu) : au-delà, la boucle est
 * plus courte plutôt que plus espacée.
 */
export function loopFrameCount(fps: Rational, seconds: number, max: number): number {
  return Math.max(1, Math.min(max, Math.round((seconds * fps.num) / fps.den)));
}

/** Instants (flicks) de `count` images consécutives depuis `startFrame`, espacés d'une frame. */
export function loopTimes(fps: Rational, count: number, startFrame = 0): Flicks[] {
  return Array.from({ length: count }, (_, i) => frameToFlicks(startFrame + i, fps));
}

/** Période d'une boucle de lecture de `seconds`, arrondie à un nombre entier d'images. */
export function loopPeriodMs(fps: Rational, seconds: number): number {
  return loopFrameCount(fps, seconds, Number.MAX_SAFE_INTEGER) * frameMs(fps);
}
