import { createStore } from "../../lib/store";
import { MCP_IDLE_HIDE_MS } from "./cursor";

/**
 * Un client MCP travaille sur le projet : son nom, tant qu'il lit ou modifie quelque chose.
 * Un client MCP ne dit pas quand il a fini : l'état s'éteint après `MCP_IDLE_HIDE_MS` sans
 * nouvelle activité (comme son curseur). Allume le contour lumineux de la fenêtre (`McpGlow`).
 */
export const mcpWorkingStore = createStore<{ name: string } | null>(null);

let timer: ReturnType<typeof setTimeout> | null = null;

/** Une lecture ou une transaction du client `name` vient d'arriver. */
export function markMcpActivity(name: string): void {
  if (timer) clearTimeout(timer);
  if (mcpWorkingStore.get()?.name !== name) mcpWorkingStore.set({ name });
  timer = setTimeout(() => {
    timer = null;
    mcpWorkingStore.set(null);
  }, MCP_IDLE_HIDE_MS);
}
