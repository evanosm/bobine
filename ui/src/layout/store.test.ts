import { beforeEach, describe, expect, it, vi } from "vitest";

// Aucune IPC dans les tests : on enregistre les commandes appelées pour vérifier que changer de
// layout n'en envoie AUCUNE vers le projet ou le lecteur (seulement l'écriture de layouts.json).
const calls: string[] = [];
vi.mock("../bindings", () => ({
  commands: new Proxy(
    {},
    {
      get:
        (_target, name: string) =>
        (..._args: unknown[]) => {
          calls.push(name);
          return Promise.resolve(null);
        },
    },
  ),
  events: {},
}));

import defaults from "../actions/default-shortcuts.json";
import { actionsForCombo } from "../actions/shortcuts";
import { commands } from "../bindings";
import { playheadStore } from "../project/playhead";
import { projectStore } from "../project/useProject";
import { selectionStore } from "../state/selection";
import {
  closePanel,
  customizeStore,
  drawerStore,
  exitMaximized,
  hasMaximizedPanel,
  isPanelOpen,
  layoutStore,
  maximizedStore,
  openPanel,
  parseLayoutFile,
  resetLayout,
  saveNamedLayout,
  setAgentCollapsed,
  setLibraryOpen,
  showLibraryTab,
  switchWorkspace,
  toggleLibrary,
  userLayoutId,
  withWorkspace,
} from "./store";
import { defaultLayout, panelsIn } from "./tree";
import { WORKSPACES } from "./workspaces";

const PANELS = [
  "media",
  "viewer",
  "inspector",
  "timeline",
  "history",
  "stats",
  "transcript",
  "text",
  "transitions",
];

beforeEach(() => {
  vi.useFakeTimers();
  calls.length = 0;
  layoutStore.set(parseLayoutFile(null, PANELS));
  drawerStore.set(null);
  customizeStore.set(false);
});

describe("layouts de travail (V0)", () => {
  it("Montage est le layout par défaut", () => {
    expect(layoutStore.get().active).toBe("editing");
    expect(layoutStore.get().current).toEqual(defaultLayout());
  });

  it("seul Montage reste (Alt+1) : l'export s'ouvre sur la scène, pas dans un layout", () => {
    expect(WORKSPACES.map((w) => w.id)).toEqual(["editing"]);
    expect(WORKSPACES.map((w) => w.digit)).toEqual([1]);
    expect(actionsForCombo(defaults, "alt+code:digit2")).toEqual([]);
  });

  it("un fichier resté sur l'ancien écran d'export (0.6.0) se charge sur Montage sans planter", () => {
    const file = {
      version: 2,
      active: "export",
      custom: {
        export: { type: "tabs", id: "right", panels: ["viewer", "export"], active: "export" },
      },
      named: {
        Rendu: {
          base: "export",
          tree: { type: "tabs", id: "a", panels: ["viewer", "export"], active: "export" },
        },
      },
    };
    const state = parseLayoutFile(file, PANELS);
    expect(state.active).toBe("editing");
    expect(state.current).toEqual(defaultLayout());
    expect(state.custom).toEqual({});
    expect(state.named.Rendu?.base).toBe("editing");
    expect(panelsIn(state.named.Rendu?.tree ?? defaultLayout())).not.toContain("export");
    expect(withWorkspace(state, "export")).toBe(state);
  });

  it("un fichier de layouts qui cite un layout ou un panneau supprimés se charge sur le layout par défaut", () => {
    const file = {
      version: 2,
      active: "derush",
      custom: {
        derush: { type: "tabs", id: "t", panels: ["media", "trackine"], active: "trackine" },
      },
      named: {
        Ancien: {
          base: "trackine",
          tree: { type: "tabs", id: "a", panels: ["trackine", "figine"], active: "trackine" },
        },
      },
      library: { open: true, tab: "trackine" },
    };
    const state = parseLayoutFile(file, PANELS);
    expect(state.active).toBe("editing");
    expect(state.current).toEqual(defaultLayout());
    expect(state.custom).toEqual({});
    expect(state.named.Ancien?.base).toBe("editing");
    expect(panelsIn(state.named.Ancien?.tree ?? defaultLayout())).not.toContain("trackine");
    expect(state.library.tab).toBe("media");
  });

  it("changer de layout ne touche ni le projet, ni la sélection, ni la tête de lecture", () => {
    const project = projectStore.get();
    selectionStore.set({ clips: ["c1", "c2"], marker: null, media: ["m1"] });
    playheadStore.set({ seconds: 12.5, playing: true });
    const selection = selectionStore.get();
    const playhead = playheadStore.get();

    saveNamedLayout("Revue");
    switchWorkspace("editing");
    switchWorkspace(userLayoutId("Revue"));
    vi.runAllTimers();

    expect(projectStore.get()).toBe(project);
    expect(selectionStore.get()).toBe(selection);
    expect(playheadStore.get()).toBe(playhead);
    // Seule IPC : la sauvegarde de layouts.json (aucun dispatch, seek, play…).
    expect(calls).toEqual(["writeUiConfig"]);
    expect(commands).toBeDefined();
  });

  it("changer de layout garde la conversation de l'agent telle quelle", () => {
    setAgentCollapsed(false);
    saveNamedLayout("Revue");
    switchWorkspace("editing");
    expect(layoutStore.get().agentCollapsed).toBe(false);
  });

  it("chaque layout garde sa personnalisation, « Réinitialiser » la retire", () => {
    saveNamedLayout("Nu");
    switchWorkspace("editing");
    openPanel("inspector"); // ancré dans l'arbre de Montage
    const customized = layoutStore.get().current;
    expect(panelsIn(customized)).toContain("inspector");
    switchWorkspace(userLayoutId("Nu"));
    expect(panelsIn(layoutStore.get().current)).not.toContain("inspector");
    switchWorkspace("editing");
    expect(layoutStore.get().current).toEqual(customized);
    resetLayout();
    expect(layoutStore.get().current).toEqual(defaultLayout());
  });

  it("dans Montage, Médias s'ouvre dans la bibliothèque et l'Historique dans le tiroir", () => {
    setLibraryOpen(false);
    openPanel("media");
    expect(layoutStore.get().library).toEqual({ open: true, tab: "media" });
    expect(isPanelOpen("media")).toBe(true);
    expect(panelsIn(layoutStore.get().current)).not.toContain("media");
    openPanel("history");
    expect(drawerStore.get()).toBe("history");
    expect(panelsIn(layoutStore.get().current)).not.toContain("history");
  });

  it("la bibliothèque se replie (⌘1) et se rouvre sur le même onglet, sans toucher à l'arbre", () => {
    const tree = layoutStore.get().current;
    showLibraryTab("transcript");
    toggleLibrary();
    expect(layoutStore.get().library).toEqual({ open: false, tab: "transcript" });
    expect(isPanelOpen("transcript")).toBe(false);
    toggleLibrary();
    expect(layoutStore.get().library).toEqual({ open: true, tab: "transcript" });
    expect(layoutStore.get().current).toBe(tree);
  });

  it("fermer l'onglet affiché replie la bibliothèque", () => {
    showLibraryTab("transitions");
    closePanel("transitions");
    expect(layoutStore.get().library.open).toBe(false);
  });

  it("changer de layout garde la bibliothèque telle quelle", () => {
    showLibraryTab("text");
    saveNamedLayout("Revue");
    switchWorkspace("editing");
    expect(layoutStore.get().library).toEqual({ open: true, tab: "text" });
  });

  it("l'onglet de la bibliothèque survit au fichier, le tiroir repart fermé ; un onglet inconnu repart sur Médias", () => {
    const kept = parseLayoutFile(
      { version: 2, library: { open: true, tab: "transitions" } },
      PANELS,
    );
    expect(kept.library).toEqual({ open: false, tab: "transitions" });
    const unknown = parseLayoutFile({ version: 2, library: { open: true, tab: "mixer" } }, PANELS);
    expect(unknown.library).toEqual({ open: false, tab: "media" });
  });

  it("l'agent démarre rangé dans la pastille, même si l'ancien fichier gardait la sidebar ouverte", () => {
    expect(layoutStore.get().agentCollapsed).toBe(true);
    const state = parseLayoutFile({ version: 2, agentCollapsed: false }, PANELS);
    expect(state.agentCollapsed).toBe(true);
  });

  it("un layout enregistré rejoint la liste et survit à un aller-retour par le fichier", () => {
    openPanel("inspector");
    saveNamedLayout("Mon montage");
    const state = layoutStore.get();
    expect(state.active).toBe(userLayoutId("Mon montage"));
    const file = JSON.parse(
      JSON.stringify({
        version: 2,
        active: state.active,
        custom: state.custom,
        named: state.named,
        library: state.library,
      }),
    );
    const restored = parseLayoutFile(file, PANELS);
    expect(restored.active).toBe(userLayoutId("Mon montage"));
    expect(restored.named["Mon montage"]?.base).toBe("editing");
    expect(panelsIn(restored.current)).toContain("inspector");
  });

  it("un fichier du M3 (version 1) garde les layouts nommés et repart du nouveau Montage", () => {
    const v1 = {
      version: 1,
      current: { type: "tabs", id: "t", panels: ["viewer", "media", "timeline"], active: "viewer" },
      named: {
        Ancien: { type: "tabs", id: "a", panels: ["viewer", "timeline"], active: "viewer" },
      },
      activeName: "builtin:audio",
    };
    const state = parseLayoutFile(v1, PANELS);
    expect(state.active).toBe("editing");
    expect(state.current).toEqual(defaultLayout());
    expect(state.named.Ancien?.base).toBe("editing");
  });

  it("un layout inconnu n'est jamais activé", () => {
    const state = layoutStore.get();
    expect(withWorkspace(state, "user:inexistant")).toBe(state);
  });
});

describe("plein écran d'un panneau", () => {
  it("Échap sort du plein écran avant de désélectionner", () => {
    // `edit.deselect` a aussi Échap : l'action de sortie doit passer la première.
    expect(actionsForCombo(defaults, "escape")[0]).toBe("window.exitMaximized");
    maximizedStore.set("viewer");
    expect(hasMaximizedPanel()).toBe(true);
    exitMaximized();
    expect(maximizedStore.get()).toBeNull();
    expect(hasMaximizedPanel()).toBe(false);
  });
});
