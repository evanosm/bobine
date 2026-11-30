import { commands } from "../../bindings";
import i18n, { tk } from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { createStore } from "../../lib/store";
import { run } from "../../project/dispatch";
import { activeSequence, projectStore } from "../../project/useProject";
import { selectionStore } from "../../state/selection";

/**
 * « Recadrer sur le visage » (P1-4 des manques TikTok) : le Rust trouve les visages du média en
 * local (YuNet, processus à part, gardés en cache) et calcule les keyframes de position
 * (`plan_reframe`, le même calcul que `layout.reframe` de Bob) ; ici on les pose en UNE
 * transaction annulable.
 */
export const reframeBusy = createStore(false);

const ERRORS = ["not_wider", "no_face", "analysis_failed", "no_video"];

/** Le geste a un sens : des clips choisis dans une séquence verticale. */
export function canReframe(): boolean {
  const sequence = activeSequence(projectStore.get().project);
  return (
    !!sequence &&
    sequence.height > sequence.width &&
    selectionStore.get().clips.length > 0 &&
    !reframeBusy.get()
  );
}

export async function reframeSelection(): Promise<void> {
  const clips = selectionStore.get().clips;
  if (clips.length === 0 || reframeBusy.get()) return;
  reframeBusy.set(true);
  notify("info", i18n.t("reframe.analysing"));
  try {
    const plan = await commands.planReframe(clips);
    const ok = await run("history.reframe", plan.commands);
    if (ok) notify("ok", i18n.t("reframe.done", { count: plan.count }));
  } catch (error) {
    if (typeof error === "string" && ERRORS.includes(error)) {
      notify("info", tk(`reframe.errors.${error}`));
    } else reportIpcError(error);
  } finally {
    reframeBusy.set(false);
  }
}
