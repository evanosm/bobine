import { timelineStore } from "../components/timeline/viewState";
import { createStore } from "../lib/store";
import { flicksToSeconds } from "../time";
import { playheadStore, seekTo, setPlaying } from "./playhead";
import { assetOf, markedRange, sourceStore, viewerDurationSeconds } from "./source";
import { projectStore } from "./useProject";

/**
 * Lecture de la plage I/O et boucle (audit du 2026-11-24, comme `/` et la boucle de Final Cut
 * Pro). La plage vient des points I/O du média du moniteur source, sinon de ceux de la séquence.
 * Un seul observateur de la tête de lecture : à la fin de la plage il s'arrête, ou revient au
 * début si la boucle est active (sans plage, la boucle reprend toute la séquence ou le média).
 */
export type PlayRange = { start: number; end: number };

/** Boucle active : la lecture revient au début de sa plage (ou du contenu) au lieu de s'arrêter. */
export const loopStore = createStore(false);

let activeRange: PlayRange | null = null;
let watching = false;

/** Points I/O du moniteur source ou de la séquence, en secondes ; `null` s'ils n'existent pas. */
export function currentRange(): PlayRange | null {
  const media = sourceStore.get().media;
  if (media) {
    const marked = markedRange(assetOf(projectStore.get().project, media));
    return marked
      ? { start: flicksToSeconds(marked.start), end: flicksToSeconds(marked.end) }
      : null;
  }
  const { inPoint, outPoint } = timelineStore.get();
  const start = inPoint ?? 0;
  const end = outPoint ?? viewerDurationSeconds();
  return (inPoint != null || outPoint != null) && end > start ? { start, end } : null;
}

/** Fin de lecture atteinte ? Pur, testé : renvoie l'action à faire. */
export function rangeStep(
  seconds: number,
  bounds: PlayRange | null,
  loop: boolean,
): "continue" | "restart" | "stop" {
  if (!bounds || seconds < bounds.end) return "continue";
  return loop ? "restart" : "stop";
}

function watch(): void {
  if (watching) return;
  watching = true;
  playheadStore.subscribe(() => {
    const { seconds, playing } = playheadStore.get();
    if (!playing) {
      activeRange = null;
      return;
    }
    const loop = loopStore.get();
    const bounds = activeRange ?? (loop ? { start: 0, end: viewerDurationSeconds() } : null);
    if (!bounds || bounds.end <= 0) return;
    const step = rangeStep(seconds, bounds, loop);
    if (step === "restart") seekTo(bounds.start);
    else if (step === "stop") {
      activeRange = null;
      setPlaying(false);
      seekTo(bounds.end);
    }
  });
}

/** Lit de l'entrée à la sortie ; sans plage, lit normalement. */
export function playRange(): void {
  watch();
  const range = currentRange();
  if (!range) {
    setPlaying(true);
    return;
  }
  activeRange = range;
  seekTo(range.start);
  setPlaying(true);
}

/** Lit une plage donnée (un moment du dérush) et s'arrête à sa fin. */
export function playSpan(range: PlayRange): void {
  watch();
  activeRange = range;
  seekTo(range.start);
  setPlaying(true);
}

export function toggleLoop(): void {
  watch();
  loopStore.set(!loopStore.get());
}
