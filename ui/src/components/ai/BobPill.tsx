import { useTranslation } from "react-i18next";
import { bindingsStore, formatCombo } from "../../actions/shortcuts";
import { useStore } from "../../lib/store";
import { AgentGlyph } from "./AgentButton";
import { buttonStateOf } from "./AgentSidebar";
import { agentViewStore } from "./agentView";
import { StyleSegment } from "./StylePill";
import { tapAgent } from "./useAgentActions";

/**
 * Pilule « Demander à Bob » sous l'image (Scène, 2026-11-27) : l'entrée de Bob dans le montage, posée sur la toile du viewer avec son propre fond,
 * à la place de la pastille flottante en bas à droite. Elle montre l'état de Bob (écoute,
 * réflexion, proposition prête) et ouvre la conversation au clic ou par son raccourci.
 * Avec des clips choisis, elle propose aussi « Habiller la sélection » (lot E1, `StyleSegment`).
 */
export function BobPill() {
  const { t } = useTranslation();
  const view = useStore(agentViewStore);
  const combo = useStore(bindingsStore)["ai.agent"]?.[0];
  // Build sans services de compte : pas de Bob.
  if (view.access === "none") return null;
  const state = buttonStateOf(view);
  return (
    <div className="flex h-10 min-w-0 max-w-[36rem] flex-1 items-center pointer-events-auto rounded-full glass shadow-[var(--shadow-float)]">
      <button
        type="button"
        data-agent-pill
        data-state={state}
        onClick={tapAgent}
        className="press flex h-10 min-w-0 flex-1 items-center gap-2.5 rounded-full pr-2 pl-1.5 text-sm text-fg-subtle transition-colors duration-(--dur-fast) ease-(--ease-out) hover:text-fg"
      >
        <AgentGlyph state={state} size="sm" />
        <span className="min-w-0 flex-1 truncate text-left">
          {view.proposal ? t("agentSidebar.expand") : t("viewer.askBob")}
        </span>
        {combo && <kbd className="kbd">{formatCombo(combo)}</kbd>}
      </button>
      <StyleSegment access={view.access} />
    </div>
  );
}
