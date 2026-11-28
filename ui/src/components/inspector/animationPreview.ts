import { type Command_Deserialize, commands } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { playheadStore, seekTo, setPlaying } from "../../project/playhead";
import { activeSequence, projectStore } from "../../project/useProject";
import { pref } from "../../settings/prefs";
import { loopPeriodMs } from "../../time";

/**
 * Aperçu au survol d'une vignette d'animation (audit 04, recommandations 2 et 9) : le viewer
 * montre la transaction SANS l'appliquer (`show_in_viewer`, rien dans l'historique). Une
 * animation ne se voit pas sur une image fixe : en mode « Rejouer le mouvement » (réglage
 * `animation.hoverPreview`), le lecteur joue la plage animée EN VRAI, donc à la cadence de la
 * séquence (une image par image de séquence), puis la tête revient au début de la plage ; au
 * départ du survol elle était ailleurs, elle y retourne. Mouvement réduit : première image fixe.
 */

/** Plage animée en secondes de séquence. */
export type PreviewWindow = { start: number; end: number };

let timer: ReturnType<typeof setInterval> | null = null;
let origin: number | null = null;
/** Un aperçu est à l'écran (sinon la fin ne renvoie rien au moteur). */
let shown = false;
let playing = false;

/** Durée mini d'un tour : un mouvement très court reste lisible avant de repartir. */
const MIN_LOOP_SECONDS = 0.5;

function stopLoop(): void {
  if (timer !== null) clearInterval(timer);
  timer = null;
  if (playing) setPlaying(false);
  playing = false;
  if (origin !== null) seekTo(origin);
  origin = null;
}

export function showAnimationPreview(
  list: Command_Deserialize[],
  window: PreviewWindow | null,
): void {
  const mode = pref<string>("animation.hoverPreview");
  if (mode === "off" || list.length === 0) return;
  shown = true;
  void commands.showInViewer({ label: "", origin: "user", commands: list }).catch(reportIpcError);
  if (timer !== null) clearInterval(timer);
  timer = null;
  if (mode !== "motion" || !window || playheadStore.get().playing) return;
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return;
  origin ??= playheadStore.get().seconds;
  seekTo(window.start);
  // Mouvement réduit : l'image de départ, fixe.
  if (globalThis.matchMedia?.("(prefers-reduced-motion: reduce)").matches) return;
  playing = true;
  setPlaying(true);
  const length = Math.max(MIN_LOOP_SECONDS, window.end - window.start);
  timer = setInterval(() => seekTo(window.start), loopPeriodMs(sequence.fps, length));
}

/** Fin du survol : le viewer revient au projet, la tête de lecture à sa place. */
export function endAnimationPreview(): void {
  if (!shown) return;
  shown = false;
  stopLoop();
  void commands.showInViewer(null).catch(reportIpcError);
}
