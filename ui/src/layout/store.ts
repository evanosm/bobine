import { commands } from "../bindings";
import { warnConfigNotSaved } from "../lib/ipc";
import { createStore, useStore } from "../lib/store";
import {
  activatePanel,
  type DropZone,
  dockPanel,
  type LayoutNode,
  movePanel,
  panelsIn,
  removePanel,
  repairLayout,
  resizeSplit,
} from "./tree";
import {
  DEFAULT_WORKSPACE,
  getWorkspace,
  isWorkspaceId,
  type WorkspaceChrome,
  type WorkspaceDef,
  type WorkspaceId,
} from "./workspaces";

/**
 * Layout courant, layouts de travail et layouts enregistrés. C'est de l'ÉTAT D'AFFICHAGE
 * (knowledge/04) : sauvegardé par utilisateur dans `layouts.json` (dossier de config de
 * l'app), jamais dans le projet, jamais via `dispatch`, sans entrée d'historique.
 */
export type UserLayout = {
  /** Layout livré dont il reprend l'habillage (colonne d'icônes, Inspector contextuel). */
  base: WorkspaceId;
  tree: LayoutNode;
};

export type LayoutState = {
  /** Layout actif : id d'un layout livré (`editing`…) ou `user:<nom>`. */
  active: string;
  /** Layout actif avant le dernier changement (« Retour » depuis Export). */
  previous: string;
  current: LayoutNode;
  /** Arbres personnalisés des layouts livrés (absent = arbre par défaut). */
  custom: Partial<Record<WorkspaceId, LayoutNode>>;
  /** Layouts enregistrés par l'utilisateur, par nom. */
  named: Record<string, UserLayout>;
  /**
   * Conversation de l'agent rangée dans la pastille « Bobine » (refonte 2026-11-19 : plus de
   * colonne permanente). Non sauvegardé : chaque lancement repart sur la pastille.
   */
  agentCollapsed: boolean;
  /** Bibliothèque « Ajouter » : dépliée ou non (⌘1) et onglet affiché. Sauvegardé. */
  library: LibraryState;
};

export type LibraryState = { open: boolean; tab: string };

const FILE_VERSION = 2;
const USER_PREFIX = "user:";

/** Onglets de la bibliothèque « Ajouter », dans l'ordre affiché (ids du registre des panneaux). */
export const LIBRARY_PANELS: readonly string[] = [
  "media",
  // Phrases (2026-11-24) : la recherche dans les transcripts n'est plus réservée au layout Dérush.
  "search",
  "text",
  "transcript",
  "transitions",
  "effects",
  "files",
  // Marketplace et extensions installées (2026-11-26).
  "extensions",
];

/** Panneaux d'appoint qui s'ouvrent dans le tiroir flottant plutôt que dans l'arbre. */
export const DRAWER_PANELS: readonly string[] = ["history", "stats"];

const DEFAULT_LIBRARY: LibraryState = { open: true, tab: "media" };

function initialState(): LayoutState {
  const editing = getWorkspace(DEFAULT_WORKSPACE);
  return {
    active: DEFAULT_WORKSPACE,
    previous: DEFAULT_WORKSPACE,
    current: editing ? editing.make() : repairLayout(null, []),
    custom: {},
    named: {},
    agentCollapsed: true,
    library: DEFAULT_LIBRARY,
  };
}

export const layoutStore = createStore<LayoutState>(initialState());

/** Panneau ouvert dans le tiroir flottant (Historique, Recherche, Stats ; non sauvegardé). */
export const drawerStore = createStore<string | null>(null);

/** « Personnaliser le layout » : en-têtes d'onglets partout, pour glisser et fermer. */
export const customizeStore = createStore(false);

let knownPanels: readonly string[] = [];
let saveTimer: ReturnType<typeof setTimeout> | null = null;

function scheduleSave(): void {
  if (saveTimer) clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    const state = layoutStore.get();
    // Le layout courant est rangé avec les autres : le fichier ne garde que les arbres par layout.
    const { custom, named } = storeCurrent(state);
    const file = {
      version: FILE_VERSION,
      active: state.active,
      custom,
      named,
      library: state.library,
    };
    const contents = JSON.stringify(file, null, 2);
    void commands.writeUiConfig("layouts", contents).catch(warnConfigNotSaved);
  }, 300);
}

function update(change: (state: LayoutState) => LayoutState): void {
  layoutStore.set(change);
  scheduleSave();
}

/** Layout livré dont dépend le layout actif (lui-même, ou la base d'un layout enregistré). */
export function baseWorkspace(state: LayoutState): WorkspaceDef {
  const id = state.active.startsWith(USER_PREFIX)
    ? state.named[state.active.slice(USER_PREFIX.length)]?.base
    : state.active;
  return getWorkspace(id ?? DEFAULT_WORKSPACE) ?? (getWorkspace(DEFAULT_WORKSPACE) as WorkspaceDef);
}

export function activeChrome(state: LayoutState = layoutStore.get()): WorkspaceChrome {
  return baseWorkspace(state).chrome;
}

/** Range l'arbre courant à sa place (personnalisation du layout actif). Pur. */
function storeCurrent(state: LayoutState): Pick<LayoutState, "custom" | "named"> {
  if (state.active.startsWith(USER_PREFIX)) {
    const name = state.active.slice(USER_PREFIX.length);
    const saved = state.named[name];
    if (!saved) return { custom: state.custom, named: state.named };
    return {
      custom: state.custom,
      named: { ...state.named, [name]: { ...saved, tree: state.current } },
    };
  }
  if (isWorkspaceId(state.active)) {
    return { custom: { ...state.custom, [state.active]: state.current }, named: state.named };
  }
  return { custom: state.custom, named: state.named };
}

/** Arbre à afficher pour un layout (personnalisé s'il l'a été, sinon celui par défaut). */
function treeFor(state: LayoutState, id: string): LayoutNode | null {
  if (id.startsWith(USER_PREFIX)) return state.named[id.slice(USER_PREFIX.length)]?.tree ?? null;
  if (!isWorkspaceId(id)) return null;
  return state.custom[id] ?? getWorkspace(id)?.make() ?? null;
}

/**
 * Change de layout (pur). Seuls l'arbre et l'habillage changent : ni le projet, ni la sélection,
 * ni la tête de lecture, ni la sidebar agent (critère de V0, testé dans `store.test.ts`).
 */
export function withWorkspace(state: LayoutState, id: string): LayoutState {
  if (id === state.active) return state;
  const stored = storeCurrent(state);
  const next = { ...state, ...stored };
  const tree = treeFor(next, id);
  if (!tree) return state;
  return { ...next, active: id, previous: state.active, current: repairLayout(tree, knownPanels) };
}

/** Lit `layouts.json` et le répare si besoin (fichier corrompu = layout par défaut). */
export async function loadLayouts(panels: readonly string[]): Promise<void> {
  knownPanels = panels;
  const text = await commands.readUiConfig("layouts").catch(() => null);
  if (!text) return;
  let raw: unknown = null;
  try {
    raw = JSON.parse(text);
  } catch {
    raw = null;
  }
  layoutStore.set(parseLayoutFile(raw, panels));
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

/**
 * Lit le contenu de `layouts.json` (pur, testé). Version 1 (M3) : les layouts enregistrés sont
 * gardés (habillage Montage), le layout courant repart du nouveau Montage par défaut.
 */
export function parseLayoutFile(raw: unknown, panels: readonly string[]): LayoutState {
  knownPanels = panels;
  const state = initialState();
  if (!isObject(raw)) return state;
  const named: Record<string, UserLayout> = {};
  if (isObject(raw.named)) {
    for (const [name, value] of Object.entries(raw.named)) {
      if (raw.version === FILE_VERSION && isObject(value)) {
        const base = isWorkspaceId(value.base) ? value.base : DEFAULT_WORKSPACE;
        named[name] = { base, tree: repairLayout(value.tree, panels) };
      } else {
        named[name] = { base: DEFAULT_WORKSPACE, tree: repairLayout(value, panels) };
      }
    }
  }
  const custom: Partial<Record<WorkspaceId, LayoutNode>> = {};
  if (raw.version === FILE_VERSION && isObject(raw.custom)) {
    for (const [id, tree] of Object.entries(raw.custom)) {
      if (isWorkspaceId(id)) custom[id] = repairLayout(tree, panels);
    }
  }
  const loaded: LayoutState = { ...state, named, custom, library: parseLibrary(raw.library) };
  const active =
    raw.version === FILE_VERSION && typeof raw.active === "string" ? raw.active : DEFAULT_WORKSPACE;
  const tree = treeFor(loaded, active);
  return tree
    ? { ...loaded, active, previous: active, current: repairLayout(tree, panels) }
    : { ...loaded, current: treeFor(loaded, DEFAULT_WORKSPACE) ?? state.current };
}

/** État de la bibliothèque relu du fichier ; absent ou invalide = dépliée sur Médias. */
function parseLibrary(raw: unknown): LibraryState {
  if (!isObject(raw)) return DEFAULT_LIBRARY;
  return {
    open: raw.open !== false,
    tab:
      typeof raw.tab === "string" && LIBRARY_PANELS.includes(raw.tab)
        ? raw.tab
        : DEFAULT_LIBRARY.tab,
  };
}

export function useLayout(): LayoutState {
  return useStore(layoutStore);
}

export function switchWorkspace(id: string): void {
  if (id === layoutStore.get().active) return;
  drawerStore.set(null);
  update((s) => withWorkspace(s, id));
}

/** Revient au layout précédent (bouton « Retour » de l'écran d'export). */
export function switchBack(): void {
  const { previous, active } = layoutStore.get();
  switchWorkspace(previous !== active ? previous : DEFAULT_WORKSPACE);
}

/** La bibliothèque « Ajouter » montre-t-elle ce panneau en ce moment ? */
function inLibrary(state: LayoutState, panel: string): boolean {
  return activeChrome(state).library && state.library.open && state.library.tab === panel;
}

export function isPanelOpen(panel: string): boolean {
  const state = layoutStore.get();
  return (
    panelsIn(state.current).includes(panel) ||
    drawerStore.get() === panel ||
    inLibrary(state, panel)
  );
}

/** Déplie la bibliothèque sur un onglet (Médias, Texte…). */
export function showLibraryTab(tab: string): void {
  // Les onglets `plugin:<id>:<panneau>` viennent des plugins activés (`extensions/panels.ts`).
  if (!LIBRARY_PANELS.includes(tab) && !tab.startsWith("plugin:")) return;
  update((s) => ({ ...s, library: { open: true, tab } }));
}

export function setLibraryOpen(open: boolean): void {
  update((s) => ({ ...s, library: { ...s.library, open } }));
}

/** ⌘1 : replie ou déplie la bibliothèque (layouts qui en ont une). */
export function toggleLibrary(): void {
  setLibraryOpen(!layoutStore.get().library.open);
}

/**
 * Ouvre un panneau. Dans un layout à bibliothèque, Médias, Texte, Transcription, Effets et
 * Transitions s'y affichent, les panneaux d'appoint (Historique…) dans le tiroir flottant ;
 * les autres sont ancrés dans l'arbre.
 */
export function openPanel(panel: string): void {
  const state = layoutStore.get();
  if (panelsIn(state.current).includes(panel)) {
    update((s) => ({ ...s, current: activatePanel(s.current, panel) }));
    return;
  }
  if (activeChrome(state).library && LIBRARY_PANELS.includes(panel)) {
    drawerStore.set(null);
    showLibraryTab(panel);
    return;
  }
  if (activeChrome(state).library && DRAWER_PANELS.includes(panel)) {
    drawerStore.set(panel);
    return;
  }
  dockIntoTree(panel);
}

function dockIntoTree(panel: string): void {
  if (drawerStore.get() === panel) drawerStore.set(null);
  update((s) => ({ ...s, current: dockPanel(s.current, panel) }));
}

/** « Épingler » un panneau du tiroir : il rejoint l'arbre (colonne latérale). */
export function pinPanel(panel: string): void {
  dockIntoTree(panel);
}

export function closePanel(panel: string): void {
  if (drawerStore.get() === panel) {
    drawerStore.set(null);
    return;
  }
  const state = layoutStore.get();
  if (inLibrary(state, panel) && !panelsIn(state.current).includes(panel)) {
    setLibraryOpen(false);
    return;
  }
  update((s) => ({
    ...s,
    current: removePanel(s.current, panel) ?? baseWorkspace(s).make(),
  }));
}

export function togglePanel(panel: string): void {
  if (isPanelOpen(panel)) closePanel(panel);
  else openPanel(panel);
}

export function showPanel(panel: string): void {
  openPanel(panel);
}

export function dropPanel(panel: string, targetTabsId: string, zone: DropZone): void {
  update((s) => ({ ...s, current: movePanel(s.current, panel, targetTabsId, zone) }));
}

export function setSplitSizes(splitId: string, sizes: number[]): void {
  update((s) => ({ ...s, current: resizeSplit(s.current, splitId, sizes) }));
}

export function selectTab(panel: string): void {
  update((s) => ({ ...s, current: activatePanel(s.current, panel) }));
}

/** « Réinitialiser le layout » : le layout actif revient à son arbre livré. */
export function resetLayout(): void {
  drawerStore.set(null);
  update((s) => {
    const base = baseWorkspace(s);
    const custom = { ...s.custom };
    delete custom[base.id];
    if (s.active.startsWith(USER_PREFIX)) return { ...s, current: base.make() };
    return { ...s, custom, current: base.make() };
  });
}

export function saveNamedLayout(name: string): void {
  const trimmed = name.trim();
  if (!trimmed) return;
  update((s) => ({
    ...s,
    named: { ...s.named, [trimmed]: { base: baseWorkspace(s).id, tree: s.current } },
    previous: s.active,
    active: `${USER_PREFIX}${trimmed}`,
  }));
}

export function deleteNamedLayout(name: string): void {
  const state = layoutStore.get();
  const base = state.named[name]?.base ?? DEFAULT_WORKSPACE;
  if (state.active === `${USER_PREFIX}${name}`) switchWorkspace(base);
  update((s) => {
    const named = { ...s.named };
    delete named[name];
    return { ...s, named };
  });
}

/** Remet un état gardé avant une action destructive (« Annuler » d'une notice, `undoable.ts`). */
export function restoreLayoutState(previous: LayoutState): void {
  drawerStore.set(null);
  update(() => previous);
}

/** Id d'un layout enregistré dans le sélecteur. */
export function userLayoutId(name: string): string {
  return `${USER_PREFIX}${name}`;
}

/** Range la conversation dans la pastille (`true`) ou l'ouvre en panneau flottant (`false`). */
export function setAgentCollapsed(collapsed: boolean): void {
  // Pas de sauvegarde : l'état n'est pas dans `layouts.json`.
  layoutStore.set((s) => ({ ...s, agentCollapsed: collapsed }));
}

/**
 * Panneau agrandi à toute la fenêtre (double-clic sur l'onglet ou touche `` ` ``, comme Premiere).
 * Pur état d'affichage, non sauvegardé : le layout reste intact dessous.
 */
export const maximizedStore = createStore<string | null>(null);

/** Dernier panneau touché (clic) : celui qu'agrandit le raccourci clavier. */
export const focusedPanelStore = createStore<string | null>(null);

export function toggleMaximized(panel: string | null = focusedPanelStore.get()): void {
  if (maximizedStore.get()) maximizedStore.set(null);
  else if (panel && isPanelOpen(panel)) maximizedStore.set(panel);
}

/** Panneau actuellement agrandi ET visible (un panneau fermé entre-temps ne compte pas). */
export function hasMaximizedPanel(): boolean {
  const panel = maximizedStore.get();
  return panel !== null && isPanelOpen(panel);
}

/** Sortie du plein écran d'un panneau (Échap, bouton). Sans effet si rien n'est agrandi. */
export function exitMaximized(): void {
  maximizedStore.set(null);
}
