import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { flicksToSeconds } from "../../time";
import { RULER_HEIGHT, timeToX } from "../timeline/geometry";
import { timelineStore } from "../timeline/viewState";
import { DownloadIcon } from "../ui/icons";
import { cancelExportTask, exportQueueStore, formatDuration, queueSummary } from "./exportStore";
import { useSmoothed } from "./useSmoothed";

/** Largeur réservée à la pastille pour la garder dans la timeline (elle est centrée sur la limite). */
const PILL_HALF = 120;

/** Où dessiner le rendu : la bande de la Scène passe sa propre échelle des temps et ses rangées. */
export type RenderPlace = {
  /** Instant (secondes) → x dans la zone. */
  x: (seconds: number) => number;
  /** Haut de la pastille. */
  pillTop: number;
  /** Partie assombrie : haut, hauteur et arrondi du bord droit. */
  dimTop: number;
  dimHeight: number;
  radius: number;
  /** Bord droit de ce qui est assombri (fin de la bande). */
  right: number;
};

/**
 * Rendu en cours (0.6.1, « export sur la scène ») : la partie pas encore rendue est assombrie et
 * une pastille « Rendu 38 % · 1 min · Arrêter » suit la limite. On continue à regarder et à
 * monter pendant ce temps (tâche figée, `export_queue.rs`).
 *
 * Deux places : sur la BANDE de la Scène (`place` donné par `BandView` : bande d'images et voix
 * assombries, pastille sur la bande d'images), et en mode Pistes sur la zone du canvas de la
 * timeline (règle et pistes, pastille sous la règle, échelle du zoom).
 */
export function RenderProgress({ width, place }: { width: number; place?: RenderPlace }) {
  const { t } = useTranslation();
  const { view } = useStore(timelineStore);
  const { running, progress: raw, waiting } = queueSummary(useStore(exportQueueStore));
  // Compositions en cours de rendu : aucune image de la plage n'est encore faite.
  const preparing = running?.status.state === "preparing";
  const [progress = 0] = useSmoothed([preparing ? 0 : raw], 250);
  if (!running || width <= 0) return null;
  const toX = place?.x ?? ((seconds: number) => timeToX(seconds, view));
  const status = running.status;
  const start = flicksToSeconds(running.range.start);
  const end = flicksToSeconds(running.range.end);
  const done = start + (end - start) * progress;
  const x0 = Math.max(0, toX(done));
  const x1 = Math.min(place?.right ?? width, toX(end));
  const eta = status.state === "encoding" ? status.eta_seconds : null;
  const text =
    status.state === "measuring"
      ? t("export.measuring")
      : [
          t(preparing ? "export.preparing" : "export.rendering", {
            percent: Math.round(raw * 100),
          }),
          eta != null && eta > 0 ? formatDuration(eta) : null,
          waiting > 0 ? t("export.queue.indicatorWaiting", { count: waiting }) : null,
        ]
          .filter(Boolean)
          .join(" · ");
  const pillX = Math.min(Math.max(toX(done), PILL_HALF), width - PILL_HALF);
  return (
    <>
      {x1 > x0 && (
        <div
          aria-hidden
          className={`pointer-events-none absolute bg-scrim ${place ? "" : "inset-y-0"}`}
          style={
            place
              ? {
                  left: x0,
                  width: x1 - x0,
                  top: place.dimTop,
                  height: place.dimHeight,
                  borderRadius: `0 ${place.radius}px ${place.radius}px 0`,
                }
              : { left: x0, width: x1 - x0 }
          }
        />
      )}
      <div
        role="status"
        className="absolute z-10 flex h-8 -translate-x-1/2 items-center gap-2 rounded-full bg-overlay pr-1 pl-3 text-2xs text-fg shadow-[var(--shadow-float)]"
        style={{ left: pillX, top: place?.pillTop ?? RULER_HEIGHT + 6 }}
      >
        <DownloadIcon size={14} className="shrink-0 text-accent" aria-hidden />
        <span
          role="progressbar"
          aria-label={running.label}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(raw * 100)}
          className="tabular whitespace-nowrap"
        >
          {text}
        </span>
        <button
          type="button"
          onClick={() => cancelExportTask(running.id)}
          className="press h-6 rounded-full px-2.5 font-medium text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover hover:text-fg"
        >
          {t("export.stop")}
        </button>
      </div>
    </>
  );
}
