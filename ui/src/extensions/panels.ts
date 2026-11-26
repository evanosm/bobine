import type { ExtensionView } from "../bindings";
import { localizedName } from "./extensions";
import { actionId } from "./protocol";

/**
 * Panneaux de plugin (lot P2) : chaque panneau déclaré (`contributes.panels`) d'un plugin activé
 * qui a une page d'interface (`ui`) devient un onglet de la bibliothèque, `plugin:<id>:<panneau>`.
 * Un panneau prévu pour l'Inspector s'affiche aussi dans la bibliothèque pour l'instant.
 */
export const PLUGIN_TAB_PREFIX = "plugin:";

export type PluginPanel = {
  /** Onglet de la bibliothèque : `plugin:<extension>:<panneau>`. */
  tab: string;
  extension: string;
  panel: string;
  title: string;
  /** Page d'interface du plugin (chemin dans son paquet). */
  ui: string;
};

export function pluginPanels(list: ExtensionView[]): PluginPanel[] {
  return list.flatMap((view) => {
    const e = view.extension;
    if (e.kind !== "plugin" || !e.enabled || !view.supported || !view.ui) return [];
    const ui = view.ui;
    return (view.contributes.panels ?? []).map((p) => ({
      tab: `${PLUGIN_TAB_PREFIX}${e.id}:${p.id}`,
      extension: e.id,
      panel: p.id,
      title: localizedName(p.title) || localizedName(e.name),
      ui,
    }));
  });
}

export function isPluginTab(tab: string): boolean {
  return tab.startsWith(PLUGIN_TAB_PREFIX);
}

/**
 * Actions de plugin à montrer dans un menu contextuel (`contributes.menus`) : `clip` (clic droit
 * sur un clip) ou `timeline` (clic droit sur la timeline). Ids du registre : `plugin.<id>.<cmd>`.
 */
export function pluginMenuActions(list: ExtensionView[], menu: "clip" | "timeline"): string[] {
  return list.flatMap((view) => {
    const e = view.extension;
    if (e.kind !== "plugin" || !e.enabled || !view.supported) return [];
    return (view.contributes.menus?.[menu] ?? []).map((cmd) => actionId(e.id, cmd));
  });
}
