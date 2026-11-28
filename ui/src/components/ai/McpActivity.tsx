import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { formatDuration } from "../export/exportStore";
import { Button } from "../ui/Button";
import { ChevronRightIcon, CloseIcon, UndoIcon } from "../ui/icons";
import { dismissMcpActivity, type McpActivity, mcpActivityStore, undoMcpActivity } from "./agent";

/** Durée d'affichage d'une notification (mise en pause au survol). */
const VISIBLE_MS = 12_000;

/**
 * Ce qu'une IA externe (client MCP) vient de faire dans le projet (Scène, 0.6.3) : une carte
 * compacte en haut à droite (fond overlay, rayon 12, ombre flottante), le titre en clair, un
 * bilan en une ligne, le détail à la demande et « Annuler ». La transaction est déjà appliquée
 * (décision de l'utilisateur) ; les clips touchés sont surlignés quelques secondes sur la
 * timeline. Plusieurs actions s'empilent : la dernière en carte, les précédentes en lignes.
 */
export function McpActivityStack() {
  const items = useStore(mcpActivityStore);
  if (items.length === 0) return null;
  const last = items.length - 1;
  return (
    <div className="pointer-events-none fixed top-12 right-3 z-50 flex w-80 flex-col gap-1.5">
      {items.map((item, i) =>
        i === last ? (
          <ActivityCard key={item.id} item={item} />
        ) : (
          <ActivityRow key={item.id} item={item} />
        ),
      )}
    </div>
  );
}

/** Entrée puis sortie en ease-out, sans ressort : opacité et léger déplacement. */
function useEntered(): boolean {
  const [entered, setEntered] = useState(false);
  useEffect(() => {
    const frame = requestAnimationFrame(() => setEntered(true));
    return () => cancelAnimationFrame(frame);
  }, []);
  return entered;
}

const SHELL =
  "pointer-events-auto bg-overlay shadow-[var(--shadow-float)] transition-[opacity,translate] duration-(--dur-base) ease-(--ease-out)";

/** Monogramme de l'agent : la marque de l'agent externe, sans rouge (le rouge est à Bob). */
function AgentMark({ client }: { client: string }) {
  return (
    <span
      aria-hidden
      className="flex size-5 shrink-0 items-center justify-center rounded-xs bg-field text-2xs font-semibold text-fg"
    >
      {client.slice(0, 1).toUpperCase()}
    </span>
  );
}

/** Les anciennes actions, repliées sur une ligne : titre et « Annuler ». */
function ActivityRow({ item }: { item: McpActivity }) {
  const { t } = useTranslation();
  const entered = useEntered();
  const shown = entered && !item.leaving;
  const undone = item.state === "undone";
  return (
    <section
      aria-label={item.label}
      className={`${SHELL} flex h-9 items-center gap-2 rounded-lg pr-1 pl-2.5 ${shown ? "translate-y-0 opacity-100" : "-translate-y-1 opacity-0"}`}
    >
      <AgentMark client={item.client} />
      <span
        className={`min-w-0 flex-1 truncate text-xs ${undone ? "text-fg-subtle line-through" : "text-fg-muted"}`}
      >
        {item.label}
      </span>
      {undone ? (
        <span className="pr-1.5 text-2xs text-fg-subtle">{t("mcpActivity.undone")}</span>
      ) : (
        <button
          type="button"
          aria-label={t("mcpActivity.undo")}
          onClick={() => void undoMcpActivity(item.id)}
          className="press flex size-7 items-center justify-center rounded-md text-fg-muted hover:bg-hover hover:text-fg"
        >
          <UndoIcon size={14} aria-hidden />
        </button>
      )}
    </section>
  );
}

function ActivityCard({ item }: { item: McpActivity }) {
  const { t } = useTranslation();
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const [open, setOpen] = useState(false);
  const entered = useEntered();
  const bar = useRef<HTMLDivElement>(null);
  const countdown = useRef<Animation | null>(null);
  const undone = item.state === "undone";
  const shown = entered && !item.leaving;

  // Compte à rebours : un filet en `scaleX` (animation du navigateur, aucun re-rendu) ; à la
  // fin, la carte se ferme. Il se fige tant que le détail est ouvert.
  useEffect(() => {
    if (undone || !bar.current?.animate) return;
    const animation = bar.current.animate(
      [{ transform: "scaleX(1)" }, { transform: "scaleX(0)" }],
      { duration: VISIBLE_MS, easing: "linear", fill: "forwards" },
    );
    animation.onfinish = () => dismissMcpActivity(item.id);
    countdown.current = animation;
    return () => {
      animation.onfinish = null;
      animation.cancel();
    };
  }, [undone, item.id]);
  // En pause au survol, au focus clavier (« Annuler » atteint au Tab) et détail ouvert.
  useEffect(() => {
    const animation = countdown.current;
    if (!animation) return;
    if (hovered || focused || open) animation.pause();
    else animation.play();
  }, [hovered, focused, open]);

  // Un compteur n'est montré que s'il apprend quelque chose que le bilan ne dit pas : la durée.
  const delta =
    Math.abs(item.deltaSeconds) >= 0.05
      ? `${item.deltaSeconds < 0 ? "−" : "+"}${formatDuration(Math.abs(item.deltaSeconds))}`
      : null;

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
      className={`${SHELL} overflow-hidden rounded-lg ${shown ? "translate-y-0 opacity-100" : "-translate-y-1 opacity-0"}`}
    >
      <div className="flex flex-col gap-1.5 px-3 pt-2.5 pb-2">
        <header className="flex items-center gap-2">
          <AgentMark client={item.client} />
          <span className="min-w-0 flex-1 truncate text-2xs text-fg-subtle">
            {undone ? t("mcpActivity.undone") : item.client}
          </span>
          <button
            type="button"
            aria-label={t("dialogs.close")}
            className="press -mr-1 flex size-6 items-center justify-center rounded-md text-fg-muted hover:bg-hover hover:text-fg"
            onClick={() => dismissMcpActivity(item.id)}
          >
            <CloseIcon size={13} aria-hidden />
          </button>
        </header>
        <p
          className={`text-sm leading-snug font-medium ${undone ? "text-fg-subtle line-through" : "text-fg"}`}
        >
          {item.label}
        </p>
        {!undone && item.headline && <p className="text-xs text-fg-muted">{item.headline}</p>}

        {!undone && open && item.summary.length > 0 && (
          <ul className="flex max-h-40 flex-col gap-0.5 overflow-y-auto text-2xs text-fg-muted">
            {item.summary.map((line, i) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: deux commandes peuvent se décrire pareil
              <li key={i} className="flex gap-1.5">
                <span aria-hidden className="mt-[7px] size-1 shrink-0 rounded-full bg-fg-subtle" />
                <span className="min-w-0">{line}</span>
              </li>
            ))}
          </ul>
        )}

        {!undone && (
          <footer className="flex items-center gap-2 pt-0.5">
            {item.summary.length > 0 && (
              <button
                type="button"
                aria-expanded={open}
                onClick={() => setOpen((v) => !v)}
                className="press -ml-1 flex h-7 items-center gap-0.5 rounded-md px-1 text-2xs text-fg-muted hover:text-fg"
              >
                <ChevronRightIcon
                  size={12}
                  aria-hidden
                  className="transition-transform duration-(--dur-fast) ease-(--ease-out) data-[open=true]:rotate-90"
                  data-open={open}
                />
                {t("mcpActivity.detail")}
              </button>
            )}
            <span className="tabular min-w-0 flex-1 truncate text-right text-2xs text-fg-subtle">
              {delta}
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
      </div>
      {!undone && (
        <div className="h-0.5 bg-transparent">
          {/* Temps restant, discret : un filet neutre en `scaleX` (V0 : transform et opacité). */}
          <div ref={bar} className="h-full origin-left bg-fg-subtle/40" />
        </div>
      )}
    </section>
  );
}
