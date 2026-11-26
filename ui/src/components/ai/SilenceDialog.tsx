import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { SilenceParams } from "../../bindings";
import { useStore } from "../../lib/store";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { SparklesIcon } from "../ui/icons";
import { NumberField } from "../ui/NumberField";
import { aiStatusesStore } from "./models";
import { computeSilencePlan, silenceDialog, targetsTranscribed } from "./silences";

/** « euh, ben ,, bah » → ["euh", "ben", "bah"]. */
export function parseHesitations(text: string): string[] {
  return text
    .split(",")
    .map((w) => w.trim())
    .filter(Boolean);
}

/**
 * Réglages de la suppression des silences (knowledge/06). Chaque réglage a sa valeur par
 * défaut et un bouton de réinitialisation. « Calculer » recalcule la prévisualisation.
 */
export function SilenceDialog() {
  const { t } = useTranslation();
  const { open, params: initial } = useStore(silenceDialog);
  const transcribed = targetsTranscribed(useStore(aiStatusesStore));
  const [params, setParams] = useState<SilenceParams | null>(initial);
  // Texte libre du champ des hésitations : découpé en liste seulement à la sortie du champ et au
  // calcul, sinon la virgule tapée disparaît aussitôt.
  const [hesitationText, setHesitationText] = useState(initial?.hesitations.join(", ") ?? "");
  useEffect(() => {
    setParams(initial);
    setHesitationText(initial?.hesitations.join(", ") ?? "");
  }, [initial]);
  if (!params) return null;
  const set = (change: Partial<SilenceParams>) => setParams({ ...params, ...change });
  const withHesitations = (): SilenceParams => ({
    ...params,
    hesitations: parseHesitations(hesitationText),
  });
  const rms = params.detection.type === "rms";
  const close = () => silenceDialog.set({ open: false, params });

  return (
    <Dialog
      open={open}
      onClose={close}
      title={
        <span className="flex items-center gap-2">
          <span className="ai-gradient flex h-5 w-5 items-center justify-center rounded-sm text-white">
            <SparklesIcon size={13} aria-hidden />
          </span>
          {t("silences.title")}
        </span>
      }
      actions={
        <>
          <Button variant="ghost" onClick={close}>
            {t("dialogs.cancel")}
          </Button>
          <Button variant="primary" onClick={() => void computeSilencePlan(withHesitations())}>
            {t("silences.compute")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col">
        <NumberField
          label={t("silences.minSilence")}
          value={params.min_silence}
          unit="s"
          defaultValue={0.5}
          min={0.1}
          max={10}
          step={0.05}
          precision={2}
          onCommit={(v) => set({ min_silence: v })}
        />
        <NumberField
          label={t("silences.margin")}
          value={params.margin}
          unit="s"
          defaultValue={0.15}
          min={0}
          max={2}
          step={0.01}
          precision={2}
          onCommit={(v) => set({ margin: v })}
        />
        <label className="flex h-8 items-center gap-2 pl-5.5 text-sm text-fg-muted">
          <span className="w-24">{t("silences.detection")}</span>
          <select
            aria-label={t("silences.detection")}
            value={params.detection.type}
            onChange={(e) =>
              set({
                detection:
                  e.target.value === "rms" ? { type: "rms", threshold_db: -40 } : { type: "vad" },
              })
            }
            className="h-7 flex-1 field px-1.5 text-fg outline-none"
          >
            <option value="vad">{t("silences.vad")}</option>
            <option value="rms">{t("silences.rms")}</option>
          </select>
        </label>
        {rms && params.detection.type === "rms" && (
          <NumberField
            label={t("silences.threshold")}
            value={params.detection.threshold_db}
            unit="dB"
            defaultValue={-40}
            min={-80}
            max={-10}
            onCommit={(v) => set({ detection: { type: "rms", threshold_db: v } })}
          />
        )}
        {transcribed && (
          <label className="flex h-8 items-center gap-2 pl-5.5 text-sm text-fg-muted">
            <input
              type="checkbox"
              className="accent-accent"
              checked={params.cut_hesitations}
              onChange={(e) => set({ cut_hesitations: e.target.checked })}
            />
            {t("silences.hesitations")}
          </label>
        )}
        {transcribed && params.cut_hesitations && (
          <input
            aria-label={t("silences.hesitationList")}
            value={hesitationText}
            onChange={(e) => setHesitationText(e.target.value)}
            onBlur={() => set({ hesitations: parseHesitations(hesitationText) })}
            className="ml-5.5 h-7 field px-2 text-sm text-fg outline-none"
          />
        )}
        <label className="flex h-8 items-center gap-2 pl-5.5 text-sm text-fg-muted">
          <input
            type="checkbox"
            className="accent-accent"
            checked={params.cut_repetitions}
            onChange={(e) => set({ cut_repetitions: e.target.checked })}
          />
          {t("silences.repetitions")}
        </label>
        <label className="flex h-8 items-center gap-2 pl-5.5 text-sm text-fg-muted">
          <input
            type="checkbox"
            className="accent-accent"
            checked={params.cut_retakes ?? false}
            onChange={(e) => set({ cut_retakes: e.target.checked })}
          />
          {t("silences.retakes")}
        </label>
        <label className="flex h-8 items-center gap-2 pl-5.5 text-sm text-fg-muted">
          <span className="w-24">{t("silences.mode")}</span>
          <select
            aria-label={t("silences.mode")}
            value={params.mode}
            onChange={(e) => set({ mode: e.target.value === "disable" ? "disable" : "ripple" })}
            className="h-7 flex-1 field px-1.5 text-fg outline-none"
          >
            <option value="ripple">{t("silences.ripple")}</option>
            <option value="disable">{t("silences.disable")}</option>
          </select>
        </label>
      </div>
    </Dialog>
  );
}
