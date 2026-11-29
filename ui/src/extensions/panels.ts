import type { ExtensionView, PanelPlace } from "../bindings";
import { localizedName } from "./extensions";
import { actionId } from "./protocol";

/**
 * Panneaux de plugin (lot P2) : chaque panneau déclaré (`contributes.panels`) d'un plugin activé
 * qui a une page d'interface (`ui`) devient un onglet de la bibliothèque, `plugin:<id>:<panneau>`.
 * Un panneau prévu pour l'Inspector s'affiche aussi dans la bibliothèque pour l'instant.
 * Un panneau `stage` (0.6.5) n'entre pas dans le tiroir : il prend la scène (`extensions/stage.ts`).
 */
export const PLUGIN_TAB_PREFIX = "plugin:";

export type PluginPanel = {
  /** Onglet de la bibliothèque : `plugin:<extension>:<panneau>`. */
  tab: string;
  extension: string;
  panel: string;
  title: string;
  /** Icône du manifeste (chemin dans le paquet), `null` = icône générique. */
  icon: string | null;
  /** `stage` (0.6.5) : prend toute la scène, hors de la bibliothèque (`extensions/stage.ts`). */
  place: PanelPlace;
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
      icon: view.icon ?? null,
      place: p.where,
      ui,
    }));
  });
}

export function isPluginTab(tab: string): boolean {
  return tab.startsWith(PLUGIN_TAB_PREFIX);
}

/** Les commandes d'un plugin dans un menu contextuel. Ids du registre : `plugin.<id>.<cmd>`. */
export type PluginMenuGroup = {
  extension: string;
  name: string;
  /** Icône du manifeste (chemin dans le paquet), `null` = icône générique. */
  icon: string | null;
  actions: string[];
};

/**
 * Commandes de plugin (`contributes.menus`) rangées par plugin, un sous-menu chacun sous « Plugins » :
 * `clip` (clic droit sur un clip), `timeline` (partout sur la timeline). Ordre des menus, sans
 * doublon ; un plugin sans commande ici n'apparaît pas.
 */
export function pluginMenuGroups(
  list: ExtensionView[],
  menus: ("clip" | "timeline")[],
): PluginMenuGroup[] {
  return list.flatMap((view) => {
    const e = view.extension;
    if (e.kind !== "plugin" || !e.enabled || !view.supported) return [];
    const commands = menus.flatMap((menu) => view.contributes.menus?.[menu] ?? []);
    const actions = [...new Set(commands.map((cmd) => actionId(e.id, cmd)))];
    if (actions.length === 0) return [];
    return [{ extension: e.id, name: localizedName(e.name), icon: view.icon ?? null, actions }];
  });
}
