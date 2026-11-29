import type { ExtensionView } from "../bindings";
import { exitMaximized, setLibraryOpen } from "../layout/store";
import { createStore } from "../lib/store";
import { type PluginPanel, pluginPanels } from "./panels";
import { CallError } from "./protocol";

/**
 * Panneau de plugin sur la scène (0.6.5) : un panneau `where: "stage"` prend TOUTE la zone de
 * l'image (viewer, mini-barre, poignées) tant qu'il est ouvert, comme un atelier ; la timeline
 * reste dessous. Un seul à la fois, toutes extensions confondues : en ouvrir un ferme l'autre.
 * État d'affichage seulement : jamais dans le projet ni dans `layouts.json`, fermé au lancement.
 */
export type PanelKey = { extension: string; panel: string };

export const stageStore = createStore<PanelKey | null>(null);

export function sameKey(a: PanelKey | null, b: PanelKey | null): boolean {
  return a?.extension === b?.extension && a?.panel === b?.panel;
}

/**
 * Ouvre le panneau sur la scène (remplace celui qui y était). Le tiroir de la bibliothèque se
 * referme (il recouvrirait l'atelier) et un panneau agrandi rend la place ; l'Inspector reste.
 */
export function openStage(key: PanelKey): void {
  setLibraryOpen(false);
  exitMaximized();
  stageStore.set((current) => (sameKey(current, key) ? current : key));
}

/** Ferme le panneau de la scène ; avec `extension`, seulement s'il est à ce plugin. */
export function closeStage(extension?: string): void {
  stageStore.set((current) =>
    current && extension !== undefined && current.extension !== extension ? current : null,
  );
}

/** Le panneau ouvert, s'il est encore servi (plugin activé, compatible, panneau `stage` déclaré). */
export function stagePanel(list: ExtensionView[], key: PanelKey | null): PluginPanel | null {
  if (!key) return null;
  return (
    pluginPanels(list).find(
      (p) => p.place === "stage" && p.extension === key.extension && p.panel === key.panel,
    ) ?? null
  );
}

/**
 * `ui.panel.open` / `ui.panel.close` : `{ id }`, un panneau DU plugin appelant qui a une page
 * d'interface. Un autre id (panneau d'un autre plugin, inconnu) est refusé : un plugin ne
 * touche jamais à l'interface d'un autre.
 */
export function ownPanel(view: ExtensionView, params: unknown): PluginPanel {
  const id =
    typeof params === "object" && params !== null ? (params as Record<string, unknown>).id : null;
  if (typeof id !== "string" || !id) {
    throw new CallError("invalid_params", "expected { id }");
  }
  const panel = pluginPanels([view]).find((p) => p.panel === id);
  if (!panel) throw new CallError("invalid_params", `${id} is not a panel of this plugin`);
  return panel;
}

/**
 * Échap ferme le panneau de la scène (écouteur en capture sur la fenêtre de Bobine), sauf s'il
 * sert déjà à autre chose : champ de texte de l'app, menu ou dialog ouvert, tiroir de la
 * bibliothèque (il se referme d'abord). Une touche frappée DANS l'iframe du plugin ne remonte
 * jamais à Bobine (document à part) : le plugin garde Échap pour lui et appelle `ui.panel.close`
 * s'il veut que Échap ferme aussi depuis son canvas.
 */
export function escapeClosesStage(e: {
  key: string;
  defaultPrevented: boolean;
  textEntry: boolean;
  overlayOpen: boolean;
  libraryOpen: boolean;
}): boolean {
  return (
    e.key === "Escape" && !e.defaultPrevented && !e.textEntry && !e.overlayOpen && !e.libraryOpen
  );
}

/** Panneaux de plugin affichés : celui de la scène et l'onglet ouvert de la bibliothèque. */
export function openPanels(
  stage: PanelKey | null,
  library: { open: boolean; tab: string },
  list: ExtensionView[],
): PanelKey[] {
  const shown = stagePanel(list, stage);
  const tab = library.open
    ? pluginPanels(list).find((p) => p.place !== "stage" && p.tab === library.tab)
    : undefined;
  return [shown, tab].flatMap((p) => (p ? [{ extension: p.extension, panel: p.panel }] : []));
}

/** Événements `panel` à envoyer entre deux états : fermetures d'abord, puis ouvertures. */
export function panelChanges(
  before: PanelKey[],
  after: PanelKey[],
): (PanelKey & { open: boolean })[] {
  const has = (list: PanelKey[], key: PanelKey) => list.some((k) => sameKey(k, key));
  return [
    ...before.filter((k) => !has(after, k)).map((k) => ({ ...k, open: false })),
    ...after.filter((k) => !has(before, k)).map((k) => ({ ...k, open: true })),
  ];
}
