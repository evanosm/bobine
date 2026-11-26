import { type Command_Deserialize, commands } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { playheadStore, seekTo } from "../../project/playhead";
import { pref } from "../../settings/prefs";

/**
 * Aperçu au survol d'une vignette d'animation (audit 04, recommandations 2 et 9) : le viewer
 * montre la transaction SANS l'appliquer (`show_in_viewer`, rien dans l'historique). Une
 * animation ne se voit pas sur une image fixe : en mode « Rejouer le mouvement » (réglage
 * `animation.hoverPreview`), la tête de lecture parcourt la plage animée le temps du survol,
 * puis revient où elle était.
 */

/** Plage animée en secondes de séquence. */
export type PreviewWindow = { start: number; end: number };

/** Un seek toutes les 160 ms au plus : plus serré, chacun est dépassé par le suivant (CLAUDE.md). */
const STEP_MS = 160;

let timer: ReturnType<typeof setInterval> | null = null;
let origin: number | null = null;
/** Un aperçu est à l'écran (sinon la fin ne renvoie rien au moteur). */
let shown = false;

/** Instants (secondes) parcourus pour rejouer `window`, un par pas de `STEP_MS`. */
export function previewTimes(window: PreviewWindow): number[] {
  const length = Math.max(0, window.end - window.start);
  const count = Math.max(2, Math.min(24, Math.ceil((length * 1000) / STEP_MS) + 1));
  return Array.from({ length: count }, (_, i) => window.start + (length * i) / (count - 1));
}

function stopLoop(): void {
  if (timer !== null) clearInterval(timer);
  timer = null;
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
  origin ??= playheadStore.get().seconds;
  const times = previewTimes(window);
  let i = 0;
  const step = () => {
    const at = times[i % times.length];
    if (at !== undefined) seekTo(at);
    i += 1;
  };
  step();
  timer = setInterval(step, STEP_MS);
}

/** Fin du survol : le viewer revient au projet, la tête de lecture à sa place. */
export function endAnimationPreview(): void {
  if (!shown) return;
  shown = false;
  stopLoop();
  void commands.showInViewer(null).catch(reportIpcError);
}
