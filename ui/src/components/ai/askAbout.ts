import type { ContextRef } from "../../bindings";
import { setAgentCollapsed } from "../../layout/store";
import { projectStore } from "../../project/useProject";
import { focusAgentInput } from "./AgentSidebar";
import { agentDetachedStore } from "./agentView";
import { addChip, chipOf } from "./context";

/**
 * Clic droit > « Demander à l'agent » (V2) : l'élément devient une puce de contexte et le champ
 * de l'agent prend le focus.
 */
export function askAgentAbout(ref: ContextRef): void {
  addChip(chipOf(ref, projectStore.get().project));
  if (agentDetachedStore.get()) return;
  setAgentCollapsed(false);
  requestAnimationFrame(() => focusAgentInput());
}
