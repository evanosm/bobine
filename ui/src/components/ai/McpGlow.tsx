import { AnimatePresence, m } from "motion/react";
import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { mcpWorkingStore } from "./mcpPresence";

const EASE_OUT = [0.23, 1, 0.32, 1] as const;

/**
 * Un client MCP travaille sur le projet : liseré au dégradé IA autour de toute la fenêtre,
 * lueur intérieure et pastille « Claude Code travaille sur le projet ». Rien ne capte la souris.
 * Rien dans le DOM au repos (aucune animation qui tourne pour rien).
 */
export function McpGlow() {
  const { t } = useTranslation();
  const working = useStore(mcpWorkingStore);
  return (
    <AnimatePresence>
      {working && (
        <m.div
          key="mcp-glow"
          aria-live="polite"
          className="pointer-events-none fixed inset-0 z-[55]"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.28, ease: EASE_OUT }}
        >
          <div className="mcp-glow-inner" />
          <div className="mcp-glow-ring">
            <div className="mcp-glow-spin" />
          </div>
          <m.div
            className="ai-gradient absolute top-14 left-1/2 flex items-center gap-2 rounded-full px-3 py-1 text-sm font-medium text-white shadow-[var(--shadow-float)]"
            style={{ x: "-50%" }}
            initial={{ y: -12, scale: 0.92 }}
            animate={{ y: 0, scale: 1 }}
            exit={{ y: -12, scale: 0.92 }}
            transition={{ type: "spring", stiffness: 420, damping: 30 }}
          >
            <span className="agent-cursor-idle h-1.5 w-1.5 rounded-full bg-white" aria-hidden />
            {t("agentCursor.working", { name: working.name })}
          </m.div>
        </m.div>
      )}
    </AnimatePresence>
  );
}
