import { AnimatePresence, m } from "motion/react";
import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { usePref } from "../../settings/prefs";
import { cursorStore, skipReplay } from "./cursor";

/**
 * Ressort à amortissement critique : le curseur glisse vers sa cible et s'y pose sans rebond
 * (environ 400 ms), et reprend sa course en douceur si la cible change en route (rejeu,
 * lectures MCP rapprochées). Transform seulement ; `MotionConfig reducedMotion="user"` le coupe.
 */
const GLIDE = { type: "spring", stiffness: 170, damping: 26, mass: 1 } as const;
const EASE_OUT = [0.23, 1, 0.32, 1] as const;
/** Apparition : ressort vif, un léger dépassement. */
const POP = { type: "spring", stiffness: 380, damping: 17 } as const;

/**
 * Curseur « Bob » à l'écran (V2) : flèche au dégradé IA avec son nom, cible surlignée, et
 * « Passer » pendant le rejeu. Il apparaît sur place (fondu et léger zoom), glisse d'une cible
 * à l'autre, flotte doucement au repos et s'efface en fondu. Rien d'animé quand il est caché.
 */
export function AgentCursor() {
  const { t } = useTranslation();
  const cursor = useStore(cursorStore);
  const visible = usePref<boolean>("agent.showCursor");
  const thinking = cursor.status === "thinking";
  const shown = visible && cursor.status !== "hidden" && (cursor.x !== 0 || cursor.y !== 0);
  // Au repos (il réfléchit, lit ou a fini) : il flotte. Pendant le rejeu, il va droit au but.
  const idle = cursor.status !== "replaying";
  const highlight = visible && cursor.status !== "hidden" ? cursor.highlight : null;
  return (
    <div className="pointer-events-none fixed inset-0 z-[60]" aria-live="polite">
      <AnimatePresence>
        {highlight && (
          <m.div
            key={`${highlight.x},${highlight.y},${highlight.width},${highlight.height}`}
            className="ai-outline absolute"
            style={{
              left: highlight.x - 2,
              top: highlight.y - 2,
              width: highlight.width + 4,
              height: highlight.height + 4,
            }}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.2, ease: EASE_OUT }}
          />
        )}
      </AnimatePresence>
      <AnimatePresence>
        {shown && (
          <m.div
            key="cursor"
            className="absolute top-0 left-0"
            // Apparition : il jaillit de sa pointe en tournant, avec un léger rebond.
            initial={{ x: cursor.x, y: cursor.y, opacity: 0, scale: 0.2, rotate: -40 }}
            animate={{ x: cursor.x, y: cursor.y, opacity: 1, scale: 1, rotate: 0 }}
            exit={{ opacity: 0, scale: 0.6 }}
            transition={{
              x: GLIDE,
              y: GLIDE,
              opacity: { duration: 0.12, ease: EASE_OUT },
              scale: POP,
              rotate: POP,
            }}
            style={{ transformOrigin: "0 0" }}
          >
            {/* Deux ondes partent de la pointe à l'apparition (une seule fois). */}
            {[0, 0.12].map((delay) => (
              <m.span
                key={delay}
                aria-hidden
                className="absolute -top-4 -left-4 h-8 w-8 rounded-full border-2 border-accent"
                initial={{ scale: 0.2, opacity: 0.9 }}
                animate={{ scale: 2.4, opacity: 0 }}
                transition={{ duration: 0.7, delay, ease: EASE_OUT }}
              />
            ))}
            <div className={`flex items-start gap-1 ${idle ? "agent-cursor-idle" : ""}`}>
              <svg width="16" height="18" viewBox="0 0 16 18" aria-hidden className="drop-shadow">
                <defs>
                  <linearGradient id="agent-cursor-gradient" x1="0" y1="0" x2="1" y2="1">
                    <stop offset="0" style={{ stopColor: "var(--color-ai-from)" }} />
                    <stop offset="0.55" style={{ stopColor: "var(--color-ai-via)" }} />
                    <stop offset="1" style={{ stopColor: "var(--color-ai-to)" }} />
                  </linearGradient>
                </defs>
                <path
                  d="M1 1 L15 9 L8.5 10.5 L5 17 Z"
                  fill="url(#agent-cursor-gradient)"
                  stroke="white"
                  strokeWidth="1.2"
                  strokeLinejoin="round"
                />
              </svg>
              <span className="ai-gradient mt-3 flex max-w-64 items-center gap-1 rounded-md px-1.5 py-0.5 text-2xs font-medium text-white shadow-[var(--shadow-float)]">
                <span className="shrink-0">{cursor.name}</span>
                {(thinking || cursor.label) && (
                  <span className="truncate opacity-90">
                    · {thinking ? t("agentCursor.thinking") : cursor.label}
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
