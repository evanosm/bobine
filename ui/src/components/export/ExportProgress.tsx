import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { Button } from "../ui/Button";
import { cancelExportTask, exportQueueStore, formatDuration, queueSummary } from "./exportStore";
import { useSmoothed } from "./useSmoothed";

/**
 * Progression de la tâche en cours, dans le billet de l'écran d'export : barre, pourcentage,
 * temps restant et annulation (la barre du haut montre la même chose hors de cet écran). Le
 * moteur envoie quelques mesures par seconde : la barre glisse entre deux, sans à-coups.
 */
export function ExportProgress() {
  const { t } = useTranslation();
  const { running, progress: raw } = queueSummary(useStore(exportQueueStore));
  const [progress = 0] = useSmoothed([raw], 250);
  if (!running) return null;
  const status = running.status;
  const eta = status.state === "encoding" ? status.eta_seconds : null;
  const text =
    status.state === "measuring"
      ? t("export.measuring")
      : [
          t("export.progress", { percent: Math.round(raw * 100) }),
          eta != null && eta > 0 ? t("export.remaining", { time: formatDuration(eta) }) : null,
        ]
          .filter(Boolean)
          .join(" · ");
  return (
    <div className="flex flex-col gap-1.5 border-t border-border pt-3">
      <div className="flex items-center gap-3">
        <p className="tabular min-w-0 flex-1 truncate text-sm text-fg">{`${running.label} · ${text}`}</p>
        <Button variant="ghost" onClick={() => cancelExportTask(running.id)}>
          {t("export.cancel")}
        </Button>
      </div>
      <div
        role="progressbar"
        aria-label={t("export.title")}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(raw * 100)}
        className="h-1.5 overflow-hidden rounded-full bg-field"
      >
        <div
          className="h-full origin-left rounded-full bg-accent"
          style={{ transform: `scaleX(${progress})` }}
        />
      </div>
    </div>
  );
}
