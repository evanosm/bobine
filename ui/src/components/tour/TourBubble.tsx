import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { tk } from "../../i18n";
import { useLayout } from "../../layout/store";
import { notify } from "../../lib/notifications";
import { useStore } from "../../lib/store";
import { silenceBusy } from "../ai/silences";
import { Button } from "../ui/Button";
import { stepNumber, type TourStep } from "./steps";
import { comboLabel } from "./tips";
import { endTour, sendTourEvent, type Tour, tourRemoveSilences, tourStore } from "./tour";

/**
 * Bulle de la découverte (V9) : ancrée à l'élément de l'étape (`data-tour`), qui est entouré
 * d'un anneau. « Passer » toujours visible. Sans élément visible (Ctrl+Z, fin), la bulle se pose
 * en bas au centre. La position suit l'élément (panneaux redimensionnés, barre qui apparaît).
 */
const WIDTH = 320;
const GAP = 12;
const MARGIN = 12;

/** Élément visé par l'étape ; `null` = bulle libre. */
function anchorOf(step: TourStep, workspace: string): string | null {
  switch (step) {
    case "agent":
      return "agent-button";
    case "silences":
      return "timeline";
    case "apply":
      return "proposal-apply";
    case "export":
      return workspace === "export" ? "preset-shorts" : "export-button";
    default:
      return null;
  }
}

/** Premier élément visible portant cet ancrage (la sidebar et la barre ont chacune un Appliquer). */
function findAnchor(id: string): DOMRect | null {
  for (const el of document.querySelectorAll(`[data-tour="${id}"]`)) {
    const rect = el.getBoundingClientRect();
    if (rect.width > 0 && rect.height > 0) return rect;
  }
  return null;
}

function useAnchorRect(id: string | null): DOMRect | null {
  const [rect, setRect] = useState<DOMRect | null>(null);
  useEffect(() => {
    if (!id) {
      setRect(null);
      return;
    }
    let previous = "";
    const measure = () => {
      const next = findAnchor(id);
      const key = next ? `${next.x},${next.y},${next.width},${next.height}` : "";
      if (key !== previous) {
        previous = key;
        setRect(next);
      }
    };
    measure();
    // Léger et sans observateur par élément : l'ancre peut apparaître, changer ou disparaître.
    const timer = setInterval(measure, 200);
    window.addEventListener("resize", measure);
    return () => {
      clearInterval(timer);
      window.removeEventListener("resize", measure);
    };
  }, [id]);
  return rect;
}

/** Bulle sous l'ancre si la place le permet, sinon au-dessus ; jamais hors de la fenêtre. */
function bubblePosition(rect: DOMRect | null): { left: number; top?: number; bottom?: number } {
  const viewportWidth = window.innerWidth;
  const viewportHeight = window.innerHeight;
  if (!rect) return { left: (viewportWidth - WIDTH) / 2, bottom: 32 };
  const left = Math.min(
    Math.max(MARGIN, rect.left + rect.width / 2 - WIDTH / 2),
    viewportWidth - WIDTH - MARGIN,
  );
  const below = rect.bottom + GAP;
  if (below + 180 < viewportHeight) return { left, top: below };
  return { left, bottom: viewportHeight - rect.top + GAP };
}

export function TourBubble() {
  const tour = useStore(tourStore);
  const { active } = useLayout();
  const anchor = tour ? anchorOf(tour.step, active) : null;
  const rect = useAnchorRect(anchor);
  if (!tour) return null;
  return (
    <>
      {rect && (
        <span
          aria-hidden
          className="tour-ring pointer-events-none fixed z-50 rounded-lg ring-2 ring-accent ring-offset-2 ring-offset-bg"
          style={{ left: rect.left, top: rect.top, width: rect.width, height: rect.height }}
        />
      )}
      <section
        key={tour.step}
        aria-live="polite"
        // Bulle en billet de pellicule sombre (encart Fondateur du site), dans les deux thèmes.
        className="float-in film-ticket film-dark fixed z-50 flex flex-col gap-3 px-4 pt-6 pb-4 text-sm"
        style={{ width: WIDTH, ...bubblePosition(rect) }}
      >
        <span aria-hidden className="film-perf" />
        <StepContent tour={tour} />
      </section>
    </>
  );
}

function StepContent({ tour }: { tour: Tour }) {
  const { t } = useTranslation();
  const done = tour.step === "done";
  const combos: Record<string, string> = {
    agent: comboLabel("ai.agent", "mod+<"),
    undo: comboLabel("edit.undo", "mod+z"),
    redo: comboLabel("edit.redo", "mod+shift+z"),
  };
  return (
    <>
      <header className="flex items-center justify-between gap-2">
        <span className="edge-num flex items-center gap-2">
          {!done && <span aria-hidden className="live-dot" />}
          {done ? t("tour.finished") : t("tour.progress", { step: stepNumber(tour), total: 3 })}
        </span>
        {!done && (
          <button
            type="button"
            onClick={endTour}
            className="text-2xs text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:text-fg"
          >
            {t("tour.skip")}
          </button>
        )}
      </header>
      <div className="flex flex-col gap-1">
        <h2 className="text-md font-semibold text-fg">{tk(`tour.steps.${tour.step}.title`)}</h2>
        <p className="text-fg-muted">
          {tk(`tour.steps.${tour.step}.body`, { combo: combos[tour.step] ?? "" })}
        </p>
      </div>
      <StepActions tour={tour} />
    </>
  );
}

/**
 * Action d'une étape qui lance un calcul (silences) : désactivée et « Analyse… »
 * tant qu'il tourne, pour qu'un second clic ne relance pas tout.
 */
function WorkButton({
  label,
  busy: running,
  work,
}: {
  label: string;
  busy: boolean;
  work: () => Promise<void>;
}) {
  const { t } = useTranslation();
  const [starting, setStarting] = useState(false);
  const busy = starting || running;
  return (
    <Button
      variant="primary"
      disabled={busy}
      aria-busy={busy || undefined}
      onClick={() => {
        setStarting(true);
        void work()
          .catch((e: unknown) => notify("error", String(e)))
          .finally(() => setStarting(false));
      }}
    >
      {busy ? t("tour.working") : label}
    </Button>
  );
}

function StepActions({ tour }: { tour: Tour }) {
  const { t } = useTranslation();
  const silencesRunning = useStore(silenceBusy);
  switch (tour.step) {
    case "agent":
      return (
        <div className="flex justify-end">
          <Button variant="ghost" onClick={() => sendTourEvent({ type: "manual" })}>
            {t("tour.withoutAi")}
          </Button>
        </div>
      );
    case "silences":
      return (
        <div className="flex justify-end">
          <WorkButton
            label={t("tour.removeSilences")}
            busy={silencesRunning}
            work={tourRemoveSilences}
          />
        </div>
      );
    case "done":
      return (
        <div className="flex justify-end">
          <Button variant="primary" onClick={endTour}>
            {t("tour.finish")}
          </Button>
        </div>
      );
    default:
      return null;
  }
}
