import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { formatDuration } from "../export/exportStore";
import { Button } from "../ui/Button";
import { CheckIcon, CloseIcon, SparklesIcon, UndoIcon } from "../ui/icons";
import { dismissMcpActivity, type McpActivity, mcpActivityStore, undoMcpActivity } from "./agent";

/** Durée d'affichage d'une notification (mise en pause au survol). */
const VISIBLE_MS = 12_000;

/**
 * Ce qu'une IA externe (client MCP) vient de faire dans le projet : en haut à droite, bordé
 * du dégradé IA, avec les commandes en clair, le bilan (clips, durée) et « Annuler ». La
 * transaction est déjà appliquée (décision de l'utilisateur) ; les clips touchés sont
 * surlignés quelques secondes sur la timeline.
 */
export function McpActivityStack() {
  const items = useStore(mcpActivityStore);
  if (items.length === 0) return null;
  return (
    <div className="pointer-events-none fixed top-12 right-3 z-50 flex w-96 flex-col gap-2">
      {items.map((item) => (
        <ActivityCard key={item.id} item={item} />
      ))}
    </div>
  );
}

function ActivityCard({ item }: { item: McpActivity }) {
  const { t } = useTranslation();
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const [entered, setEntered] = useState(false);
  const bar = useRef<HTMLDivElement>(null);
  const countdown = useRef<Animation | null>(null);
  const undone = item.state === "undone";

  // Entrée : glisse depuis la droite (désactivé si l'OS réduit les animations, via tokens.css).
  useEffect(() => {
    const frame = requestAnimationFrame(() => setEntered(true));
    return () => cancelAnimationFrame(frame);
  }, []);

  // Compte à rebours : la barre se vide en `scaleX` (animation du navigateur, aucun re-rendu) ;
  // à la fin, la notification se ferme.
  useEffect(() => {
    if (undone || !bar.current?.animate) return;
    const animation = bar.current.animate(
      [{ transform: "scaleX(1)" }, { transform: "scaleX(0)" }],
      {
        duration: VISIBLE_MS,
        easing: "linear",
        fill: "forwards",
      },
    );
    animation.onfinish = () => dismissMcpActivity(item.id);
    countdown.current = animation;
    return () => {
      animation.onfinish = null;
      animation.cancel();
    };
  }, [undone, item.id]);
  // En pause au survol ET quand le focus clavier est dans la carte (« Annuler » atteint au Tab).
  useEffect(() => {
    const animation = countdown.current;
    if (!animation) return;
    if (hovered || focused) animation.pause();
    else animation.play();
  }, [hovered, focused]);

  const stats = [
    item.added > 0 && t("mcpActivity.added", { count: item.added }),
    item.modified > 0 && t("mcpActivity.modified", { count: item.modified }),
    item.removed > 0 && t("mcpActivity.removed", { count: item.removed }),
    Math.abs(item.deltaSeconds) >= 0.05 &&
      `${item.deltaSeconds < 0 ? "−" : "+"}${formatDuration(Math.abs(item.deltaSeconds))}`,
  ].filter((v): v is string => Boolean(v));

  return (
    <section
      aria-live="polite"
      aria-label={item.label}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      onFocus={() => setFocused(true)}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) setFocused(false);
      }}
      className={`ai-gradient pointer-events-auto rounded-lg p-px shadow-[var(--shadow-float)] transition-[opacity,translate] duration-(--dur-base) ease-(--ease-out) ${
        entered ? "translate-x-0 opacity-100" : "translate-x-4 opacity-0"
      }`}
    >
      <div className="flex flex-col gap-2 overflow-hidden rounded-[calc(var(--radius-lg)-1px)] bg-surface-raised p-3">
        <header className="flex items-center gap-2">
          <span className="ai-gradient flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-white">
            {undone ? <UndoIcon size={14} aria-hidden /> : <SparklesIcon size={14} aria-hidden />}
          </span>
          <div className="flex min-w-0 flex-1 flex-col">
            <span className="text-2xs text-fg-muted">
              {undone ? t("mcpActivity.undone") : t("mcpActivity.title", { client: item.client })}
            </span>
            <span
              className={`truncate text-sm font-medium ${undone ? "text-fg-muted line-through" : "text-fg"}`}
            >
              {item.label}
            </span>
          </div>
          <button
            type="button"
            aria-label={t("dialogs.close")}
            className="self-start text-fg-muted hover:text-fg"
            onClick={() => dismissMcpActivity(item.id)}
          >
            <CloseIcon size={14} aria-hidden />
          </button>
        </header>

        {!undone && item.summary.length > 0 && (
          <ul className="flex flex-col gap-0.5 text-2xs text-fg-muted">
            {item.summary.slice(0, 5).map((line, i) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: deux commandes peuvent se décrire pareil
              <li key={i} className="flex gap-1.5">
                <CheckIcon size={11} className="mt-0.5 shrink-0 text-ok" aria-hidden />
                <span className="min-w-0 truncate">{line}</span>
              </li>
            ))}
            {item.summary.length > 5 && (
              <li className="pl-4">{t("proposal.more", { count: item.summary.length - 5 })}</li>
            )}
          </ul>
        )}

        {!undone && (
          <footer className="flex items-center gap-2">
            <span className="tabular min-w-0 flex-1 truncate text-2xs text-fg-subtle">
              {stats.join(" · ")}
            </span>
            <Button
              variant="secondary"
              icon={UndoIcon}
              onClick={() => void undoMcpActivity(item.id)}
            >
              {t("mcpActivity.undo")}
            </Button>
          </footer>
        )}

        {!undone && (
          <div className="-mx-3 -mb-3 h-0.5 bg-field">
            {/* Compte à rebours en `scaleX` (V0 : transform et opacité seulement). */}
            <div ref={bar} className="ai-gradient h-full origin-left" />
          </div>
        )}
      </div>
    </section>
  );
}
