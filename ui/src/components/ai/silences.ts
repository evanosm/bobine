import { commands, type SilenceParams, type TaskState } from "../../bindings";
import i18n from "../../i18n";
import { notify } from "../../lib/notifications";
import { createStore } from "../../lib/store";
import { translateCommandError } from "../../project/dispatch";
import { propose } from "../../project/proposal";
import { activeSequence, projectStore } from "../../project/useProject";
import { selectionStore } from "../../state/selection";
import { formatDuration } from "../export/exportStore";
import { timelineStore } from "../timeline/viewState";

/**
 * Suppression des silences et hésitations (knowledge/06, brique 2) : calcule le plan en Rust
 * (VAD + transcript), puis le montre en prévisualisation. Rien n'est appliqué sans clic sur
 * « Appliquer ». « Ajuster » rouvre les réglages et recalcule sans refaire l'analyse.
 */

/** Réglages ouverts (dialog), avec les derniers paramètres utilisés. */
export const silenceDialog = createStore<{ open: boolean; params: SilenceParams | null }>({
  open: false,
  params: null,
});
export const silenceBusy = createStore(false);

/** Clips visés : la sélection, sinon tous les clips audio de la piste cible ou de toute la séquence. */
function targets(): string[] {
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return [];
  const selected = selectionStore.get().clips;
  if (selected.length > 0) return selected;
  const target = timelineStore.get().target;
  const audio = sequence.tracks.filter(
    (t) => t.kind === "audio" && !t.locked && (!target || t.id === target),
  );
  const tracks =
    audio.length > 0 ? audio : sequence.tracks.filter((t) => t.kind === "audio" && !t.locked);
  return tracks.flatMap((t) => t.clips.map((c) => c.id));
}

/** Un des clips visés vient-il d'un média transcrit ? Sans transcription, pas d'hésitations à couper. */
export function targetsTranscribed(statuses: Record<string, TaskState>): boolean {
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return false;
  const ids = new Set(targets());
  return sequence.tracks.some((t) =>
    t.clips.some(
      (c) => ids.has(c.id) && c.source.type === "media" && statuses[c.source.id]?.state === "ready",
    ),
  );
}

/** Ouvre les réglages (la première fois : valeurs par défaut de la langue de l'interface). */
export async function openSilenceRemoval(): Promise<void> {
  const current = silenceDialog.get().params;
  const params = current ?? (await commands.defaultSilenceParams(i18n.language));
  silenceDialog.set({ open: true, params });
}

/** Calcule le plan avec ces réglages et le propose en prévisualisation. */
export async function computeSilencePlan(params: SilenceParams): Promise<void> {
  const list = targets();
  if (list.length === 0) {
    notify("info", i18n.t("silences.noTarget"));
    return;
  }
  silenceDialog.set({ open: false, params });
  silenceBusy.set(true);
  try {
    const plan = await commands.planSilenceRemoval(list, params);
    if (plan.commands.length === 0) {
      notify("info", i18n.t("silences.nothing"));
      return;
    }
    const removed = plan.removed_seconds ?? 0;
    const total = plan.total_seconds ?? 0;
    propose({
      label: i18n.t("silences.label", { removed: formatDuration(removed) }),
      origin: "ai",
      commands: plan.commands,
      cuts: plan.cuts,
      changed: [],
      removedSeconds: removed,
      totalSeconds: total,
      summary: [],
      adjust: () => silenceDialog.set({ open: true, params }),
      settle: true,
    });
  } catch (error) {
    notify(
      "error",
      `${i18n.t("silences.failed")} ${typeof error === "string" ? error : translateCommandError(error)}`,
    );
  } finally {
    silenceBusy.set(false);
  }
}
