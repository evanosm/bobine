import type { Action } from "../actions/registry";
import { isPanelOpen, togglePanel } from "../layout/store";

/** Ce dont les actions ont besoin d'un panneau (sous-ensemble de `PanelDef`). */
export type PanelEntry = { id: string; titleKey: string };

/**
 * Une action « afficher / masquer » par panneau du registre. Le menu Fenêtre et la palette
 * sont construits depuis ces actions : un panneau ajouté au registre y apparaît sans autre
 * code (critère de knowledge/04, testé dans `actions.test.ts`).
 */
export function panelActions(panels: PanelEntry[]): Action[] {
  return panels.map((panel) => ({
    id: `window.toggle.${panel.id}`,
    labelKey: "window.toggle",
    labelValues: { panelKey: panel.titleKey },
    group: "window" as const,
    run: () => togglePanel(panel.id),
    checked: () => isPanelOpen(panel.id),
  }));
}
