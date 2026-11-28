import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { useStore } from "../../lib/store";
import { Badge, Button } from "../ui/Button";
import { StopIcon } from "../ui/icons";
import { languageName } from "./languages";
import { aiDetailsStore, aiStatusesStore } from "./models";
import { approach, remainingLabel, remainingSeconds, stageKey } from "./transcribeProgress";

/**
 * Avancement affiché d'une transcription : rejoint la valeur reçue de Rust image par image
 * (à la fréquence de l'écran, sans saut), directement si le mouvement réduit est demandé.
 */
function useShownProgress(target: number, active: boolean): number {
  const [shown, setShown] = useState(target);
  const latest = useRef(target);
  latest.current = target;
  useEffect(() => {
    if (!active) {
      setShown(0);
      return;
    }
    const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    let last = performance.now();
    let frame = requestAnimationFrame(function tick(now) {
      setShown((current) =>
        still ? latest.current : approach(current, latest.current, now - last),
      );
      last = now;
      frame = requestAnimationFrame(tick);
    });
    return () => cancelAnimationFrame(frame);
  }, [active]);
  return shown;
}

/** Ce qu'il faut pour afficher une transcription en cours ; `null` si ce média n'en a pas. */
function useTranscribeView(media: string) {
  const state = useStore(aiStatusesStore)[media];
  const detail = useStore(aiDetailsStore)[media];
  const active = state?.state === "running" || state?.state === "pending";
  const target = state?.state === "running" ? (state.progress ?? 0) : 0;
  const shown = useShownProgress(target, active);
  // Seule l'étape « transcription » a un avancement ; les autres sont brèves.
  const measured = detail?.stage === "transcribing";
  const left = remainingSeconds(detail?.estimate ?? null, shown);
  return active
    ? { stage: detail?.stage ?? null, language: detail?.language ?? null, measured, shown, left }
    : null;
}

function Bar({ value }: { value: number | null }) {
  return value === null ? (
    <span className="ai-gradient-running block h-0.5 w-full rounded-full" />
  ) : (
    <span className="block h-0.5 w-full overflow-hidden rounded-full bg-field">
      <span
        className="block h-full origin-left bg-accent"
        style={{ transform: `scaleX(${Math.min(1, value)})` }}
      />
    </span>
  );
}

/** Puce du panneau Médias : étape, pourcentage et fine barre ; le détail est dans l'infobulle. */
export function TranscribeBadge({ media }: { media: string }) {
  const { t, i18n } = useTranslation();
  const view = useTranscribeView(media);
  if (!view) return null;
  const percent = Math.round(view.shown * 100);
  const hint = [
    view.language ? languageName(view.language, i18n.language) : null,
    view.left !== null ? t(...labelArgs(view.left)) : null,
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <Badge tone="info" {...(hint ? { title: hint } : {})}>
      {t(stageKey(view.stage))}
      {view.measured && <span className="tabular">{percent} %</span>}
      <span className="w-6">
        <Bar value={view.measured ? view.shown : null} />
      </span>
    </Badge>
  );
}

function labelArgs(seconds: number) {
  const { key, count } = remainingLabel(seconds);
  return [key, { count }] as const;
}

/** Bloc du panneau Transcription : étape, langue, pourcentage, barre, temps restant et Arrêter. */
export function TranscribeStatus({ media }: { media: string }) {
  const { t, i18n } = useTranslation();
  const view = useTranscribeView(media);
  if (!view) return null;
  return (
    <div className="flex flex-col gap-2 p-4">
      <div className="flex items-baseline gap-2 text-sm">
        <span className="min-w-0 flex-1 truncate text-fg">
          {t(stageKey(view.stage))}
          {view.language && (
            <span className="text-fg-muted"> · {languageName(view.language, i18n.language)}</span>
          )}
        </span>
        {view.measured && (
          <span className="tabular text-fg-muted">{Math.round(view.shown * 100)} %</span>
        )}
      </div>
      <Bar value={view.measured ? view.shown : null} />
      <div className="flex h-7 items-center justify-between gap-2 text-2xs text-fg-muted">
        <span className="tabular">{view.left !== null ? t(...labelArgs(view.left)) : ""}</span>
        <Button
          variant="ghost"
          icon={StopIcon}
          onClick={() => void commands.cancelTranscription().catch(reportIpcError)}
        >
          {t("transcribeStatus.stop")}
        </Button>
      </div>
    </div>
  );
}
