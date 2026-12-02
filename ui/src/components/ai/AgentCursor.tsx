import { AnimatePresence, m } from "motion/react";
import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { usePref } from "../../settings/prefs";
import { AgentGlyph } from "./AgentButton";
import { cursorStore, skipReplay } from "./cursor";

/**
 * Glissé en ease-out (pas de ressort, refonte Scène) : le curseur va vers sa cible et s'y pose sans rebond
 * (environ 400 ms), et reprend sa course en douceur si la cible change en route (rejeu,
 * lectures MCP rapprochées). Transform et opacité seulement ; `MotionConfig reducedMotion="user"` le coupe.
 */
const EASE_OUT = [0.23, 1, 0.32, 1] as const;
const GLIDE = { duration: 0.4, ease: EASE_OUT } as const;
/** L'aura suit la pointe un peu en retard : une traîne de lumière pendant le trajet. */
const TRAIL = { duration: 0.62, ease: EASE_OUT } as const;
/** Apparition : courte, sans dépassement. */
const POP = { duration: 0.28, ease: EASE_OUT } as const;

/**
 * Curseur « Bob » à l'écran (V2, refait le 2026-12-02 pour la DA pellicule) : flèche au dégradé
 * de l'IA posée sur une aura braise et rouge (lueurs du billet Fondateur), et un billet sombre
 * avec la tête de Bob, son nom et ce qu'il fait. L'aura respire quand il réfléchit et traîne
 * derrière la pointe quand il se déplace ; une onde part de la pointe à chaque nouvelle cible.
 * Rien d'animé quand il est caché.
 */
export function AgentCursor() {
  const { t } = useTranslation();
  const cursor = useStore(cursorStore);
  const visible = usePref<boolean>("agent.showCursor");
  const thinking = cursor.status === "thinking";
  const shown = visible && cursor.status !== "hidden" && (cursor.x !== 0 || cursor.y !== 0);
  // Au repos (il réfléchit, lit ou a fini) : il flotte. Pendant le rejeu, il va droit au but.
  const idle = cursor.status !== "replaying";
  const busy = cursor.status === "thinking" || cursor.status === "reading";
  const highlight = visible && cursor.status !== "hidden" ? cursor.highlight : null;
  return (
    <div className="pointer-events-none fixed inset-0 z-[60]" aria-live="polite">
      <AnimatePresence>
        {highlight && (
          <m.div
            key={`${highlight.x},${highlight.y},${highlight.width},${highlight.height}`}
            className="ai-outline agent-cursor-target absolute"
            style={{
              left: highlight.x - 2,
              top: highlight.y - 2,
              width: highlight.width + 4,
              height: highlight.height + 4,
            }}
            initial={{ opacity: 0, scale: 1.04 }}
            animate={{ opacity: 1, scale: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.24, ease: EASE_OUT }}
          />
        )}
      </AnimatePresence>
      <AnimatePresence>
        {shown && (
          <m.div
            key="aura"
            aria-hidden
            className="absolute top-0 left-0"
            initial={{ x: cursor.x, y: cursor.y, opacity: 0, scale: 0.4 }}
            animate={{ x: cursor.x, y: cursor.y, opacity: 1, scale: 1 }}
            exit={{ opacity: 0, scale: 0.5 }}
            transition={{ x: TRAIL, y: TRAIL, opacity: POP, scale: POP }}
          >
            <span className={`agent-cursor-aura ${busy ? "agent-cursor-aura-busy" : ""}`} />
          </m.div>
        )}
      </AnimatePresence>
      <AnimatePresence>
        {shown && (
          <m.div
            key="cursor"
            className="absolute top-0 left-0"
            // Apparition : il sort de sa pointe en tournant, sans rebond.
            initial={{ x: cursor.x, y: cursor.y, opacity: 0, scale: 0.3, rotate: -30 }}
            animate={{ x: cursor.x, y: cursor.y, opacity: 1, scale: 1, rotate: 0 }}
            exit={{ opacity: 0, scale: 0.7 }}
            transition={{
              x: GLIDE,
              y: GLIDE,
              opacity: { duration: 0.14, ease: EASE_OUT },
              scale: POP,
              rotate: POP,
            }}
            style={{ transformOrigin: "0 0" }}
          >
            {/* Une onde part de la pointe à chaque nouvelle cible (et à l'apparition). */}
            <m.span
              key={`${Math.round(cursor.x)},${Math.round(cursor.y)}`}
              aria-hidden
              className="agent-cursor-ring absolute -top-5 -left-5 h-10 w-10 rounded-full"
              initial={{ scale: 0.2, opacity: 0.9 }}
              animate={{ scale: 1.9, opacity: 0 }}
              transition={{ duration: 0.75, delay: 0.32, ease: EASE_OUT }}
            />
            <div className={`flex items-start gap-1.5 ${idle ? "agent-cursor-idle" : ""}`}>
              <svg
                width="18"
                height="20"
                viewBox="0 0 18 20"
                aria-hidden
                className="agent-cursor-arrow"
              >
                <defs>
                  <linearGradient id="agent-cursor-gradient" x1="0" y1="0" x2="1" y2="1">
                    <stop offset="0" style={{ stopColor: "var(--color-ai-from)" }} />
                    <stop offset="0.55" style={{ stopColor: "var(--color-ai-via)" }} />
                    <stop offset="1" style={{ stopColor: "var(--color-ai-to)" }} />
                  </linearGradient>
                </defs>
                <path
                  d="M1.5 1.5 L16.5 10 Q16.9 10.4 16.4 10.7 L9.6 12 L6 18.4 Q5.6 18.9 5.3 18.3 Z"
                  fill="url(#agent-cursor-gradient)"
                  stroke="var(--ticket-fg)"
                  strokeWidth="1.3"
                  strokeLinejoin="round"
                />
              </svg>
              <span className="agent-cursor-ticket mt-3.5 flex max-w-64 items-center gap-1.5 rounded-full py-0.5 pr-2.5 pl-0.5 text-2xs">
                <AgentGlyph state={busy ? "thinking" : "idle"} size="xs" />
                <span className="shrink-0 font-semibold">{cursor.name}</span>
                {(thinking || cursor.label) && (
                  <span className="truncate text-(--ticket-muted)">
                    {thinking ? t("agentCursor.thinking") : cursor.label}
                  </span>
                )}
              </span>
            </div>
          </m.div>
        )}
      </AnimatePresence>
      {cursor.status === "replaying" && (
        <button
          type="button"
          onClick={skipReplay}
          className="pointer-events-auto fixed right-4 bottom-4 rounded-md bg-surface-raised px-2.5 py-1 text-sm text-fg shadow-[var(--shadow-float)] hover:bg-field-hover"
        >
          {t("agentCursor.skip")}
        </button>
      )}
    </div>
  );
}
