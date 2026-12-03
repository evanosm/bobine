import { useEffect, useRef } from "react";
import defaults from "../../actions/default-shortcuts.json";
import { useActions } from "../../actions/registry";
import { layoutStore, openPanel, setAgentCollapsed, setLibraryOpen } from "../../layout/store";
import { activeCommands, proposalStore } from "../../project/proposal";
import { selectionStore } from "../../state/selection";
import { focusAgentInput } from "./AgentSidebar";
import { AgentKey } from "./agentKey";
import { agentDetachedStore, agentViewStore, receiveDictation, runAgentAction } from "./agentView";
import { dismissedSelection } from "./context";
import { conversationsStore, currentConversation } from "./conversation";
import { pickerStore, startPicker } from "./pick/picker";
import { cancelVoice, startVoice, stopVoice, voiceStore } from "./voice";

/** Combinaisons de l'agent par défaut (la fenêtre détachée n'a pas le registre). */
export const AGENT_KEY_COMBOS: string[] = (defaults as Record<string, string[]>)["ai.agent"] ?? [];

/** Le champ de l'agent a-t-il le focus ? */
function inputFocused(): boolean {
  return document.activeElement?.hasAttribute("data-agent-input") ?? false;
}

/**
 * Appui bref sur `Ctrl+<` (ou pastille « Bobine », menu, palette) : ouvre la conversation
 * flottante et donne le focus à son champ ; si c'est déjà fait, la range dans la pastille.
 * Conversation détachée : met sa fenêtre au premier plan.
 */
export function tapAgent(): void {
  if (agentDetachedStore.get()) {
    runAgentAction({ type: "detach" });
    return;
  }
  if (layoutStore.get().agentCollapsed) {
    setAgentCollapsed(false);
    requestAnimationFrame(() => focusAgentInput());
    return;
  }
  if (inputFocused()) {
    (document.activeElement as HTMLElement | null)?.blur();
    setAgentCollapsed(true);
    return;
  }
  focusAgentInput();
}

/**
 * Actions de l'agent (V2), déclarées dans le registre comme les autres : clavier, palette,
 * menus en dérivent. `ai.agent` est un geste en deux temps (appui bref, maintien, double appui).
 */
export function useAgentActions(): void {
  const key = useRef<AgentKey | null>(null);
  if (!key.current) {
    key.current = new AgentKey({
      toggle: tapAgent,
      startListening: (handsFree) => {
        if (!agentDetachedStore.get()) setAgentCollapsed(false);
        void startVoice(handsFree);
      },
      stopListening: () =>
        void stopVoice().then((text) => {
          if (text) receiveDictation(text);
          if (!agentDetachedStore.get()) requestAnimationFrame(() => focusAgentInput());
        }),
    });
  }

  // Échap pendant l'écoute : le micro se ferme, rien n'est transcrit.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || voiceStore.get().status !== "listening") return;
      e.preventDefault();
      e.stopPropagation();
      key.current?.reset();
      cancelVoice();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  useActions([
    {
      id: "ai.agent",
      labelKey: "actions.ai.agent",
      group: "ai",
      run: tapAgent,
      keyDown: () => key.current?.down(performance.now()),
      keyUp: () => key.current?.up(performance.now()),
      whileTyping: true,
    },
    {
      id: "ai.pick",
      labelKey: "actions.ai.pick",
      group: "ai",
      run: () => {
        if (!agentDetachedStore.get()) setAgentCollapsed(false);
        startPicker();
      },
      checked: () => pickerStore.get().active,
      whileTyping: true,
    },
    {
      id: "ai.dictate",
      labelKey: "actions.ai.dictate",
      group: "ai",
      run: () => {
        if (voiceStore.get().status === "listening") runAgentAction({ type: "voiceStop" });
        else {
          if (!agentDetachedStore.get()) setAgentCollapsed(false);
          runAgentAction({ type: "voiceStart", handsFree: true });
        }
      },
      checked: () => voiceStore.get().status === "listening",
    },
    {
      id: "ai.newConversation",
      labelKey: "actions.ai.newConversation",
      group: "ai",
      run: () => runAgentAction({ type: "newConversation" }),
      enabled: () => currentConversation(conversationsStore.get()).messages.length > 0,
    },
    {
      id: "ai.detach",
      labelKey: "actions.ai.detach",
      group: "ai",
      run: () => runAgentAction({ type: agentDetachedStore.get() ? "attach" : "detach" }),
      checked: () => agentDetachedStore.get(),
    },
    // Scène (0.6.1) : « Demander » de la mini-barre. La conversation s'ouvre, la sélection en
    // puce de contexte (même si on l'avait écartée), le champ prêt à écrire.
    {
      id: "ai.askSelection",
      labelKey: "actions.ai.askSelection",
      group: "ai",
      run: askAboutSelection,
      enabled: () =>
        selectionStore.get().clips.length > 0 && agentViewStore.get().access !== "none",
    },
    // Dérush (lot D3) : le panneau des moments, dans la colonne latérale.
    {
      id: "ai.derush",
      labelKey: "actions.ai.derush",
      group: "ai",
      run: openDerush,
    },
    {
      id: "ai.applyProposal",
      labelKey: "actions.ai.applyProposal",
      group: "ai",
      // ⌘↵ applique aussi depuis le champ de Bob : un seul raccourci, partout.
      whileTyping: true,
      run: () => runAgentAction({ type: "apply" }),
      enabled: () => {
        const proposal = proposalStore.get();
        return proposal !== null && !proposal.error && activeCommands(proposal).length > 0;
      },
    },
    {
      id: "ai.rejectProposal",
      labelKey: "actions.ai.rejectProposal",
      group: "ai",
      run: () => runAgentAction({ type: "cancelProposal" }),
      enabled: () => proposalStore.get() !== null,
    },
  ]);
}

/** Ouvre le panneau Dérush ; le tiroir de la bibliothèque se range pour laisser voir l'image. */
export function openDerush(): void {
  setLibraryOpen(false);
  openPanel("derush");
}

/** Ouvre Bob sur la sélection : sa puce de contexte revient, le champ prend le focus. */
export function askAboutSelection(): void {
  dismissedSelection.set(null);
  if (agentDetachedStore.get()) {
    runAgentAction({ type: "detach" });
    return;
  }
  setAgentCollapsed(false);
  requestAnimationFrame(() => focusAgentInput());
}
