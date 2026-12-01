import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { formatDuration } from "../export/exportStore";
import { Button } from "../ui/Button";
import { BobIcon, ChatIcon, CloseIcon, UndoIcon } from "../ui/icons";
import {
  askAgain,
  type BobDone,
  bobDoneStore,
  dismissBobDone,
  undoBobDone,
  VISIBLE_MS,
} from "./bobDone";

/**
 * Ce que Bob vient de faire (2026-12-01) : sa proposition est déjà appliquée, la barre au bas de
 * la timeline en donne le bilan (« 5 éléments ajoutés · 41 min 25 s en moins · 20 crédits »),
 * avec « Annuler » et « Redemander autrement ». Elle s'efface d'elle-même (`bobDone.ts`).
 */
export function BobDoneBar() {
  const done = useStore(bobDoneStore);
  if (!done) return null;
  return <DoneBar key={done.messageId} done={done} />;
}

function DoneBar({ done }: { done: BobDone }) {
  const { t } = useTranslation();
  const [entered, setEntered] = useState(false);
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const remaining = useRef(VISIBLE_MS);
  const applied = done.state === "applied";
  const paused = hovered || focused;

  useEffect(() => {
    const frame = requestAnimationFrame(() => setEntered(true));
    return () => cancelAnimationFrame(frame);
  }, []);
  // Compte à rebours en pause au survol et au focus clavier (« Annuler » atteint au Tab).
  useEffect(() => {
    if (!applied || paused) return;
    const started = Date.now();
    const timer = setTimeout(dismissBobDone, remaining.current);
    return () => {
      clearTimeout(timer);
      remaining.current -= Date.now() - started;
    };
  }, [applied, paused]);

  const shown = entered && !done.leaving;
  return (
    <section
      aria-live="polite"
      aria-label={t("proposal.doneRegion")}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      onFocus={() => setFocused(true)}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) setFocused(false);
      }}
      className={`pointer-events-auto flex max-w-[calc(100%-2rem)] items-center gap-2 rounded-lg bg-overlay py-1.5 pr-1.5 pl-3 text-sm shadow-[var(--shadow-float)] transition-[opacity,translate] duration-(--dur-base) ease-(--ease-out) ${shown ? "translate-y-0 opacity-100" : "translate-y-1 opacity-0"}`}
    >
      <span className="flex shrink-0 items-center justify-center text-accent">
        <BobIcon size={13} aria-hidden />
      </span>
      {applied ? (
        <>
          <span className="tabular min-w-0 truncate font-medium text-fg" title={done.label}>
            {done.headline || done.label}
            {done.gainSeconds > 0 && (
              <span className="text-fg-muted">
                {" · "}
                {t("proposal.gain", { duration: formatDuration(done.gainSeconds) })}
              </span>
            )}
          </span>
          {done.cost && (
            <span className="tabular shrink-0 text-2xs text-fg-subtle">{done.cost}</span>
          )}
          <Button variant="ghost" icon={ChatIcon} onClick={() => void askAgain()}>
            {t("proposal.reformulate")}
          </Button>
          <Button variant="secondary" icon={UndoIcon} onClick={() => void undoBobDone()}>
            {t("proposal.undo")}
          </Button>
        </>
      ) : (
        <span className="min-w-0 truncate text-fg-muted">{t("proposal.undone")}</span>
      )}
      <button
        type="button"
        aria-label={t("dialogs.close")}
        onClick={dismissBobDone}
        className="press flex size-7 shrink-0 items-center justify-center rounded-md text-fg-muted hover:bg-hover hover:text-fg"
      >
        <CloseIcon size={13} aria-hidden />
      </button>
    </section>
  );
}
