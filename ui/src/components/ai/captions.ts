import { commands } from "../../bindings";
import i18n from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { createStore, newId } from "../../lib/store";
import { captionStyleChoice, captionWords } from "../../project/captionStyles";
import { generateCommands } from "../../project/captions";
import { run } from "../../project/dispatch";
import { activeSequence, projectStore } from "../../project/useProject";
import { transcribe } from "./models";

/**
 * « Générer les sous-titres » (0.6.3) : le Rust calcule les sous-titres calés sur les mots des
 * transcripts (`plan_captions`, le même calcul que l'outil `add_captions` de Bob) ; ici on les pose
 * en UNE transaction annulable. Sans transcription, une ligne propose de transcrire d'abord.
 */
export const captionsBusy = createStore(false);

export async function generateCaptions(): Promise<void> {
  const project = projectStore.get().project;
  const sequence = activeSequence(project);
  if (!project || !sequence || captionsBusy.get()) return;
  captionsBusy.set(true);
  try {
    const id = `sub-${newId()}`;
    const plan = await commands.planCaptions(
      id,
      `${id}-c`,
      i18n.t("captions.track"),
      false,
      captionWords(captionStyleChoice.get()),
    );
    const first = plan.missing[0];
    if (first) {
      notify("info", i18n.t("captions.needTranscript"), {
        label: i18n.t("captions.transcribe"),
        run: () => void transcribe(first),
      });
      return;
    }
    // Le montage a pu changer pendant le calcul : on retire les pistes de sous-titres d'aujourd'hui.
    const now = activeSequence(projectStore.get().project) ?? sequence;
    const list = generateCommands(plan, now, captionStyleChoice.get());
    if (list.length === 0) return;
    const ok = await run("history.generateCaptions", list);
    if (ok) notify("ok", i18n.t("captions.generated", { count: plan.count }));
  } catch (error) {
    // Aucun son transcrit ou aucun mot dans le montage : un message, pas une erreur technique.
    if (typeof error === "string") notify("info", i18n.t("captions.noSpeech"));
    else reportIpcError(error);
  } finally {
    captionsBusy.set(false);
  }
}
