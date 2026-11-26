import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type LanguageGuess, type ModelId, type ModelInfo } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { useStore } from "../../lib/store";
import { useProject } from "../../project/useProject";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { DownloadIcon, SparklesIcon } from "../ui/icons";
import { languageChoices, languageName } from "./languages";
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

/** Étapes : choisir le modèle, le télécharger, détecter la langue, la confirmer. */
type Step =
  | { kind: "model" }
  | { kind: "download" }
  | { kind: "detect" }
  | { kind: "language"; guesses: LanguageGuess[] };

/**
 * Fenêtre « Transcrire » : modèle (taille, état installé, dernier choix mémorisé), puis langue
 * détectée sur les premières secondes de parole et confirmée avant de lancer la transcription.
 */
export function TranscribeDialog() {
  const { t, i18n } = useTranslation();
  const prompt = useStore(transcribePrompt);
  const downloads = useStore(downloadsStore);
  const project = useProject();
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [choice, setChoice] = useState<ModelId>("whisper_small");
  const [step, setStep] = useState<Step>({ kind: "model" });
  const [language, setLanguage] = useState<string | null>(null);

  // À chaque ouverture : état des modèles, et le choix par défaut (dernier choisi, sinon le
  // plus précis déjà installé, sinon « small »).
  useEffect(() => {
    if (!prompt) return;
    setStep({ kind: "model" });
    setLanguage(null);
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
  const busy = step.kind === "download" || step.kind === "detect";

  const close = () => transcribePrompt.set(null);

  const detect = async () => {
    setPreferredModel(choice);
    if (!chosen?.installed) {
      setStep({ kind: "download" });
      try {
        await commands.downloadModel(choice);
      } catch (e) {
        notify("error", `${t("models.failed")} ${String(e)}`);
        setStep({ kind: "model" });
        return;
      }
      if (!(await waitForDownload(choice))) {
        setStep({ kind: "model" });
        return;
      }
    }
    setStep({ kind: "detect" });
    try {
      const guesses = await commands.detectLanguage(prompt.media, choice);
      setLanguage(guesses[0]?.code ?? null);
      setStep({ kind: "language", guesses });
    } catch {
      // Détection impossible (fichier sans parole…) : on laisse choisir.
      setStep({ kind: "language", guesses: [] });
    }
  };

  const start = () => {
    void startTranscription(prompt.media, choice, language);
    close();
  };

  return (
    <Dialog
      onClose={() => !busy && close()}
      title={<span className="block truncate">{t("transcribeDialog.title", { name })}</span>}
      description={t("models.explain")}
      actions={
        <>
          <Button
            variant="ghost"
            disabled={step.kind === "detect"}
            // Pendant le téléchargement : l'arrête, et on revient au choix du modèle.
            onClick={
              step.kind === "download"
                ? () => void commands.cancelModelDownload().catch(reportIpcError)
                : close
            }
          >
            {t("dialogs.cancel")}
          </Button>
          {step.kind === "language" ? (
            <Button variant="primary" icon={SparklesIcon} onClick={start}>
              {t("transcript.start")}
            </Button>
          ) : (
            <Button
              variant="primary"
              icon={chosen?.installed ? SparklesIcon : DownloadIcon}
              disabled={busy || !chosen}
              onClick={() => void detect()}
            >
              {chosen?.installed
                ? t("transcribeDialog.next")
                : t("models.download", {
                    size: formatMegabytes(chosen?.size_bytes ?? 0, i18n.language),
                  })}
            </Button>
          )}
        </>
      }
    >
      <fieldset className="flex flex-col gap-1" disabled={step.kind !== "model"}>
        <legend className="mb-1.5 text-2xs font-medium text-fg-subtle">
          {t("transcribeDialog.model")}
        </legend>
        <ModelChoices
          name="transcribe-model"
          models={models}
          choice={choice}
          onChoose={setChoice}
          locked={step.kind !== "model"}
        />
      </fieldset>

      {step.kind === "download" && (
        <ModelProgress label={t("transcribeDialog.downloading")} value={progress} />
      )}
      {step.kind === "detect" && (
        <div className="flex flex-col gap-2">
          <div className="ai-gradient-running h-0.5 rounded-full" />
          <p className="text-sm text-fg-muted">{t("transcribeDialog.detecting")}</p>
        </div>
      )}
      {step.kind === "language" && (
        <div className="float-in flex flex-col gap-2">
          <label className="flex items-center gap-3 text-sm">
            <span className="text-fg-muted">{t("transcribeDialog.language")}</span>
            <select
              className="h-8 min-w-0 flex-1 field px-2 text-sm text-fg"
              value={language ?? ""}
              onChange={(e) => setLanguage(e.target.value || null)}
            >
              <option value="">{t("transcribeDialog.auto")}</option>
              {languageChoices(step.guesses.map((g) => g.code)).map((code) => {
                const guess = step.guesses.find((g) => g.code === code);
                const percent = guess ? Math.round((guess.probability ?? 0) * 100) : null;
                return (
                  <option key={code} value={code}>
                    {languageName(code, i18n.language)}
                    {percent != null && percent > 0 ? ` (${percent} %)` : ""}
                  </option>
                );
              })}
            </select>
          </label>
          <p className="text-2xs text-fg-muted">
            {step.guesses[0]
              ? t("transcribeDialog.detected", {
                  language: languageName(step.guesses[0].code, i18n.language),
                  percent: Math.round((step.guesses[0].probability ?? 0) * 100),
                })
              : t("transcribeDialog.notDetected")}
          </p>
        </div>
      )}
    </Dialog>
  );
}
