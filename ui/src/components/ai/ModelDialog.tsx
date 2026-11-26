import { useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type ModelId } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { useStore } from "../../lib/store";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { DownloadIcon } from "../ui/icons";
import { ModelChoices, ModelProgress } from "./ModelChoices";
import { downloadsStore, formatMegabytes, modelPrompt, waitForDownload } from "./models";

/**
 * Confirmation du téléchargement d'un modèle Whisper, taille affichée (knowledge/06).
 * `small` (multilingue) par défaut ; les autres tailles restent au choix. Même liste que la
 * fenêtre « Transcrire » ; Annuler (ou Échap) arrête un téléchargement en cours.
 */
export function ModelDialog() {
  const { t, i18n } = useTranslation();
  const prompt = useStore(modelPrompt);
  const downloads = useStore(downloadsStore);
  const [choice, setChoice] = useState<ModelId>("whisper_small");
  const [busy, setBusy] = useState(false);
  if (!prompt) return null;
  const state = downloads[choice];
  // Dès le clic, avant le premier événement : barre sans pourcentage.
  const progress = state?.state === "running" ? (state.progress ?? null) : null;

  const close = (model: ModelId | null) => {
    prompt.resolve(model);
    modelPrompt.set(null);
    setBusy(false);
  };

  const start = async () => {
    setBusy(true);
    try {
      await commands.downloadModel(choice);
    } catch (e) {
      notify("error", `${t("models.failed")} ${String(e)}`);
      setBusy(false);
      return;
    }
    const ok = await waitForDownload(choice);
    // Annulé ou échoué : on revient au choix, la fenêtre reste ouverte.
    if (ok) close(choice);
    else setBusy(false);
  };

  const cancel = () => {
    if (busy) void commands.cancelModelDownload().catch(reportIpcError);
    else close(null);
  };

  return (
    <Dialog
      onClose={cancel}
      title={t("models.title")}
      description={t("models.explain")}
      actions={
        <>
          <Button variant="ghost" onClick={cancel}>
            {t("dialogs.cancel")}
          </Button>
          <Button
            variant="primary"
            icon={DownloadIcon}
            disabled={busy}
            onClick={() => void start()}
          >
            {t("models.download", {
              size: formatMegabytes(
                prompt.models.find((m) => m.id === choice)?.size_bytes ?? 0,
                i18n.language,
              ),
            })}
          </Button>
        </>
      }
    >
      <fieldset className="flex flex-col gap-1" disabled={busy}>
        <ModelChoices
          name="model"
          models={prompt.models}
          choice={choice}
          onChoose={setChoice}
          locked={busy}
        />
      </fieldset>
      {busy && <ModelProgress label={t("transcribeDialog.downloading")} value={progress} />}
    </Dialog>
  );
}
