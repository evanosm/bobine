import type { Flicks, Sequence } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import { mediaOf } from "./clipSource";
import { sourceTimeAt } from "./clipTiming";

/**
 * Identité du projet dans la barre du haut (ambiance personnelle du 2026-11-24) : sa couverture,
 * sa durée et sa dernière modification. Fonctions pures, testées dans `projectSummary.test.ts`.
 */

/**
 * Image de couverture : le PREMIER clip vidéo de la séquence (le plus tôt ; à égalité, la piste
 * la plus haute), pris au tiers de sa durée (le tout début est souvent noir ou flou). L'instant
 * du média passe par `sourceTimeAt` (vitesse, sens).
 */
export function coverFrame(sequence: Sequence | null): { media: string; time: Flicks } | null {
  if (!sequence) return null;
  let best: { media: string; time: Flicks; start: number } | null = null;
  for (const track of sequence.tracks) {
    if (track.kind !== "video") continue;
    for (const clip of track.clips) {
      const media = mediaOf(clip);
      if (!media || !clip.enabled) continue;
      if (best && clip.timeline_start >= best.start) continue;
      const local = clip.duration / FLICKS_PER_SECOND / 3;
      const time = Math.round(sourceTimeAt(clip, local) * FLICKS_PER_SECOND);
      best = { media, time, start: clip.timeline_start };
    }
  }
  return best && { media: best.media, time: best.time };
}

/** Durée lisible : « 42 s », « 3 min 04 », « 1 h 02 min » (clés `topbar.length*`). */
export function lengthParts(seconds: number): {
  key: "seconds" | "minutes" | "hours";
  h: number;
  m: string;
  s: string;
} {
  const total = Math.max(0, Math.round(seconds));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) return { key: "hours", h, m: String(m).padStart(2, "0"), s: String(s) };
  if (m > 0) return { key: "minutes", h, m: String(m), s: String(s).padStart(2, "0") };
  return { key: "seconds", h, m: "0", s: String(s) };
}

/**
 * Depuis quand le projet a changé, pour `Intl.RelativeTimeFormat` : `null` sous 45 s
 * (« à l'instant »), sinon en minutes, heures ou jours (nombre négatif = dans le passé).
 */
export function sinceEdit(
  editedAt: number,
  now: number,
): { value: number; unit: "minute" | "hour" | "day" } | null {
  const seconds = Math.max(0, (now - editedAt) / 1000);
  if (seconds < 45) return null;
  const minutes = Math.max(1, Math.round(seconds / 60));
  if (minutes < 60) return { value: -minutes, unit: "minute" };
  const hours = Math.round(minutes / 60);
  if (hours < 24) return { value: -hours, unit: "hour" };
  return { value: -Math.round(hours / 24), unit: "day" };
}
