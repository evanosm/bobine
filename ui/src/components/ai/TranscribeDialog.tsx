import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type ModelId, type ModelInfo } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { useStore } from "../../lib/store";
import { useProject } from "../../project/useProject";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { BobIcon, DownloadIcon } from "../ui/icons";
import { Tooltip } from "../ui/Tooltip";
import { LanguageCombobox } from "./LanguageCombobox";
import { readPreferredLanguage, savePreferredLanguage } from "./languages";
import { ModelChoices, ModelProgress } from "./ModelChoices";
import {
  downloadsStore,
  formatMegabytes,
  preferredModel,
  setPreferredModel,
  startTranscription,
  transcribePrompt,
  WHISPER_MODELS,
  waitForDownload,
} from "./models";

/**
 * Fenêtre « Transcrire » : modèle (taille, état installé, dernier choix mémorisé) et langue
 * (dernier choix mémorisé, sinon Automatique : Whisper la détecte pendant la transcription).
 */
export function TranscribeDialog() {
  const { t, i18n } = useTranslation();
  const prompt = useStore(transcribePrompt);
  const downloads = useStore(downloadsStore);
  const project = useProject();
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [choice, setChoice] = useState<ModelId>("whisper_small");
  const [downloading, setDownloading] = useState(false);
  // `null` = Automatique.
  const [language, setLanguage] = useState<string | null>(null);

  // À chaque ouverture : état des modèles, et le choix par défaut (dernier choisi, sinon le
  // plus précis déjà installé, sinon « small »), langue du dernier essai.
  useEffect(() => {
    if (!prompt) return;
    setDownloading(false);
    setLanguage(readPreferredLanguage());
    void commands
      .getAiModels()
      .then((all) => {
        const whisper = all.filter((m) => WHISPER_MODELS.includes(m.id));
        setModels(whisper);
        const installed = [...WHISPER_MODELS]
          .reverse()
          .find((id) => whisper.some((m) => m.id === id && m.installed));
        setChoice(preferredModel.get() ?? installed ?? "whisper_small");
      })
      .catch(reportIpcError);
  }, [prompt]);

  if (!prompt) return null;
  const media = project?.media.find((m) => m.id === prompt.media);
  const name = media?.path.split(/[\\/]/).pop() ?? prompt.media;
  const chosen = models.find((m) => m.id === choice);
  const download = downloads[choice];
  const progress = download?.state === "running" ? (download.progress ?? null) : null;

  const close = () => transcribePrompt.set(null);

  const start = async () => {
    setPreferredModel(choice);
    savePreferredLanguage(language);
    if (!chosen?.installed) {
      setDownloading(true);
      try {
        await commands.downloadModel(choice);
      } catch (e) {
        notify("error", `${t("models.failed")} ${String(e)}`);
        setDownloading(false);
        return;
      }
      if (!(await waitForDownload(choice))) {
        setDownloading(false);
        return;
      }
    }
    void startTranscription(prompt.media, choice, language);
    close();
  };

  return (
    <Dialog
      onClose={() => !downloading && close()}
      title={<span className="block truncate">{t("transcribeDialog.title", { name })}</span>}
      actions={
        <>
          <Button
            variant="ghost"
            // Pendant le téléchargement : l'arrête, et on revient au choix du modèle.
            onClick={
              downloading ? () => void commands.cancelModelDownload().catch(reportIpcError) : close
            }
          >
            {t("dialogs.cancel")}
          </Button>
          <Button
            variant="primary"
            icon={chosen?.installed ? BobIcon : DownloadIcon}
            disabled={downloading || !chosen}
            onClick={() => void start()}
          >
            {chosen?.installed
              ? t("transcript.start")
              : t("models.download", {
                  size: formatMegabytes(chosen?.size_bytes ?? 0, i18n.language),
                })}
          </Button>
        </>
      }
    >
      <fieldset className="flex flex-col gap-1" disabled={downloading}>
        <legend className="mb-1.5 text-2xs font-medium text-fg-subtle">
          {t("transcribeDialog.model")}
        </legend>
        <ModelChoices
          name="transcribe-model"
          models={models}
          choice={choice}
          onChoose={setChoice}
          locked={downloading}
        />
      </fieldset>

      <div className="flex flex-col gap-1.5">
        <Tooltip label={t("transcribeDialog.languageHelp")} side="right">
          <span className="w-fit text-2xs font-medium text-fg-subtle">
            {t("transcribeDialog.language")}
          </span>
        </Tooltip>
        <LanguageCombobox value={language} onChange={setLanguage} disabled={downloading} />
      </div>

      {downloading && <ModelProgress label={t("transcribeDialog.downloading")} value={progress} />}
    </Dialog>
  );
}
