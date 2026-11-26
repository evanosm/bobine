import { useEffect } from "react";
import { codeComboFromEvent, comboFromEvent } from "../../actions/shortcuts";
import { useStore } from "../../lib/store";
import { hideSplash } from "../home/splash";
import { TooltipProvider } from "../ui/Tooltip";
import { AgentPanel, focusAgentInput } from "./AgentSidebar";
import { AgentKey } from "./agentKey";
import { agentViewStore, sendFromDetached, startDetachedSync } from "./agentView";
import { AGENT_KEY_COMBOS } from "./useAgentActions";

/**
 * Fenêtre de l'agent détachée (V2) : seulement de la webview (pas de surface wgpu). Elle
 * affiche la vue envoyée par la fenêtre principale et lui renvoie chaque geste ; la fermer
 * rattache la sidebar sans rien perdre (tout l'état est resté dans la fenêtre principale).
 */
export function AgentWindowApp() {
  const view = useStore(agentViewStore);

  useEffect(() => {
    // Fenêtre opaque (la fenêtre principale est transparente pour le viewer wgpu).
    document.body.classList.add("bg-surface");
    hideSplash();
    startDetachedSync();
    // `Ctrl+<` marche aussi ici : appui bref = focus du champ, maintien = parler.
    const key = new AgentKey({
      toggle: () => focusAgentInput(),
      startListening: (handsFree) => sendFromDetached({ type: "voiceStart", handsFree }),
      stopListening: () => sendFromDetached({ type: "voiceStop" }),
    });
    const isAgentKey = (e: KeyboardEvent) =>
      AGENT_KEY_COMBOS.includes(comboFromEvent(e)) ||
      AGENT_KEY_COMBOS.includes(codeComboFromEvent(e));
    let down = false;
    const onDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && key.listening) {
        key.reset();
        sendFromDetached({ type: "voiceCancel" });
        return;
      }
      if (!isAgentKey(e)) return;
      e.preventDefault();
      if (e.repeat || down) return;
      down = true;
      key.down(performance.now());
    };
    const onUp = (e: KeyboardEvent) => {
      if (!down) return;
      // Relâcher la touche OU le modificateur termine le geste.
      if (isAgentKey(e) || e.key === "Control" || e.key === "Meta" || e.code === "IntlBackslash") {
        down = false;
        key.up(performance.now());
      }
    };
    window.addEventListener("keydown", onDown);
    window.addEventListener("keyup", onUp);
    return () => {
      window.removeEventListener("keydown", onDown);
      window.removeEventListener("keyup", onUp);
    };
  }, []);

  return (
    <TooltipProvider>
      <div className="flex h-screen w-screen">
        <AgentPanel view={view} act={sendFromDetached} detached />
      </div>
    </TooltipProvider>
  );
}
