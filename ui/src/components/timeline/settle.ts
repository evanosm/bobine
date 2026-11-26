import type { Clip, Sequence } from "../../bindings";
import { createStore } from "../../lib/store";
import { mediaOf } from "../../project/clipSource";
import { flicksToSeconds } from "../../time";

/**
 * Les clips glissent vers leur nouvelle place au lieu de sauter. Moment de plaisir n° 3 (V0) :
 * après « Supprimer les silences », un ressort de 300 ms ; depuis l'audit du 2026-11-24, toute
 * modification qui décale des clips (Suppr qui referme, insertion, ripple, annuler / rétablir)
 * glisse en `GLIDE_MS`. Pur affichage : le projet a déjà sa forme finale, la timeline dessine
 * seulement les clips depuis leur ancienne position (celle AFFICHÉE : un nouveau changement
 * pendant le glissement repart d'où le clip est, jamais d'un saut).
 */
export const SETTLE_MS = 300;
/** Glissement après une modification ordinaire (`--dur-base`). */
export const GLIDE_MS = 200;

/** Ancienne place d'un morceau de média sur une piste (avant la modification). */
export type Before = {
  /** Id du clip ; un morceau issu d'une coupe a un nouvel id, retrouvé par son média. */
  id?: string;
  track: string;
  /** `null` pour un texte ou une forme (V3). */
  media: string | null;
  sourceIn: number;
  duration: number;
  start: number;
};

export type Settle = { before: Before[]; startedAt: number; durationMs: number };

export const settleStore = createStore<Settle | null>(null);

/**
 * Photographie des clips d'une séquence, à prendre juste avant d'appliquer la transaction.
 * `shown` : début affiché d'un clip pendant un glissement en cours (sinon sa vraie place).
 */
export function snapshotClips(
  sequence: Sequence | null,
  shown?: (clip: Clip, track: string) => number,
): Before[] {
  if (!sequence) return [];
  return sequence.tracks.flatMap((track) =>
    track.clips.map((clip) => ({
      id: clip.id,
      track: track.id,
      media: mediaOf(clip),
      sourceIn: flicksToSeconds(clip.source_in),
      duration: flicksToSeconds(clip.duration),
      start: shown ? shown(clip, track.id) : flicksToSeconds(clip.timeline_start),
    })),
  );
}

/**
 * Où ce clip était avant (en secondes de timeline). Ancré sur le contenu : un clip rogné par
 * le début n'a pas bougé. Les morceaux issus d'une coupe ont de nouveaux ids : on retrouve leur
 * place par le média et le point d'entrée source. `null` si le clip n'existait pas.
 */
export function previousStart(clip: Clip, track: string, before: Before[]): number | null {
  const sourceIn = flicksToSeconds(clip.source_in);
  const media = mediaOf(clip);
  const same = before.find((b) => b.id === clip.id && b.track === track);
  if (same) {
    // Même durée : déplacé (ou décalé par un ripple), il glisse. Sinon rogné à la main : rien.
    const duration = flicksToSeconds(clip.duration);
    return Math.abs(duration - same.duration) < 1e-6 ? same.start : null;
  }
  if (media == null) return null;
  const old = before.find(
    (b) =>
      b.track === track &&
      b.media === media &&
      sourceIn >= b.sourceIn - 1e-6 &&
      sourceIn < b.sourceIn + b.duration,
  );
  return old ? old.start + (sourceIn - old.sourceIn) : null;
}

/**
 * Ressort critique (amortissement 1, pas de rebond) : 0 au départ, 1 à `durationMs`.
 * x(t) = 1 − (1 + ωt)·e^(−ωt), ω choisi pour atteindre 99 % à la fin.
 */
export function settleProgress(elapsedMs: number, durationMs = SETTLE_MS): number {
  if (elapsedMs >= durationMs) return 1;
  if (elapsedMs <= 0) return 0;
  const omega = 7 / durationMs; // par milliseconde
  const x = omega * elapsedMs;
  return 1 - (1 + x) * Math.exp(-x);
}

function reducedMotion(): boolean {
  return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** Lance l'animation, sauf si l'utilisateur a demandé moins d'animations à l'OS. */
export function startSettle(before: Before[], durationMs = SETTLE_MS): void {
  if (reducedMotion() || before.length === 0) return;
  settleStore.set({ before, startedAt: performance.now(), durationMs });
}

/** Début affiché d'un clip : sa vraie place, ou pendant un glissement, entre l'ancienne et elle. */
export function glidedStart(
  clip: Clip,
  track: string,
  settle: { before: Before[]; progress: number } | null | undefined,
): number {
  const start = flicksToSeconds(clip.timeline_start);
  if (!settle || settle.progress >= 1) return start;
  const from = previousStart(clip, track, settle.before);
  return from == null ? start : from + (start - from) * settle.progress;
}

/** Un clip a-t-il changé de place (même contenu, autre début) entre deux états ? */
export function anyClipMoved(before: Before[], after: Sequence): boolean {
  return after.tracks.some((track) =>
    track.clips.some((clip) => {
      const from = previousStart(clip, track.id, before);
      return from != null && Math.abs(from - flicksToSeconds(clip.timeline_start)) > 1e-6;
    }),
  );
}
