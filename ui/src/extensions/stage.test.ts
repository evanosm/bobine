import { beforeEach, describe, expect, it } from "vitest";
import type { ExtensionView } from "../bindings";
import { layoutStore, setLibraryOpen, showLibraryTab } from "../layout/store";
import { checkPermission, METHODS } from "./protocol";
import {
  closeStage,
  escapeClosesStage,
  openPanels,
  openStage,
  ownPanel,
  panelChanges,
  stagePanel,
  stageStore,
} from "./stage";

function plugin(id: string, enabled = true): ExtensionView {
  return {
    extension: {
      id,
      kind: "plugin",
      version: "2.1.0",
      name: { en: id },
      enabled,
      source: { type: "file" },
      permissions: [],
    },
    supported: true,
    has_main: true,
    ui: "dist/panel.html",
    icon: null,
    contributes: {
      panels: [
        { id: "points", title: { en: "Points" }, where: "library" },
        { id: "atelier", title: { en: "Workshop" }, where: "stage" },
      ],
    },
  };
}

const trackine = plugin("genez.trackine");
const other = plugin("genez.autre");

beforeEach(() => {
  closeStage();
  setLibraryOpen(false);
});

describe("panneau de plugin sur la scène", () => {
  it("n'en garde qu'un à la fois, toutes extensions confondues", () => {
    openStage({ extension: trackine.extension.id, panel: "atelier" });
    openStage({ extension: other.extension.id, panel: "atelier" });
    expect(stageStore.get()).toEqual({ extension: "genez.autre", panel: "atelier" });
  });

  it("referme le tiroir de la bibliothèque à l'ouverture", () => {
    showLibraryTab("media");
    openStage({ extension: trackine.extension.id, panel: "atelier" });
    expect(layoutStore.get().library.open).toBe(false);
  });

  it("ne ferme que le panneau du plugin nommé", () => {
    openStage({ extension: trackine.extension.id, panel: "atelier" });
    closeStage("genez.autre");
    expect(stageStore.get()).not.toBeNull();
    closeStage("genez.trackine");
    expect(stageStore.get()).toBeNull();
  });

  it("disparaît quand le plugin est désactivé ou désinstallé", () => {
    const key = { extension: trackine.extension.id, panel: "atelier" };
    expect(stagePanel([trackine], key)?.panel).toBe("atelier");
    expect(stagePanel([plugin("genez.trackine", false)], key)).toBeNull();
    expect(stagePanel([], key)).toBeNull();
    // Un panneau de bibliothèque ne se pose jamais sur la scène.
    expect(stagePanel([trackine], { ...key, panel: "points" })).toBeNull();
  });

  it("Échap ferme, sauf champ de texte, menu, dialog ou tiroir ouvert", () => {
    const base = {
      key: "Escape",
      defaultPrevented: false,
      textEntry: false,
      overlayOpen: false,
      libraryOpen: false,
    };
    expect(escapeClosesStage(base)).toBe(true);
    expect(escapeClosesStage({ ...base, key: "Enter" })).toBe(false);
    expect(escapeClosesStage({ ...base, defaultPrevented: true })).toBe(false);
    expect(escapeClosesStage({ ...base, textEntry: true })).toBe(false);
    expect(escapeClosesStage({ ...base, overlayOpen: true })).toBe(false);
    expect(escapeClosesStage({ ...base, libraryOpen: true })).toBe(false);
  });
});

describe("pont : ui.panel.open et ui.panel.close", () => {
  it("ne demandent aucune permission", () => {
    expect(checkPermission("ui.panel.open", [])).toBe("ui.panel.open");
    expect(checkPermission("ui.panel.close", [])).toBe("ui.panel.close");
    expect(METHODS["ui.panel.open"]).toEqual([]);
  });

  it("visent un panneau du plugin appelant", () => {
    expect(ownPanel(trackine, { id: "atelier" })).toMatchObject({
      extension: "genez.trackine",
      panel: "atelier",
      place: "stage",
    });
    expect(ownPanel(trackine, { id: "points" }).tab).toBe("plugin:genez.trackine:points");
  });

  it("refusent un id étranger ou mal formé", () => {
    for (const params of [{ id: "ailleurs" }, { id: "" }, {}, null, "atelier"]) {
      expect(() => ownPanel(trackine, params)).toThrow(
        expect.objectContaining({ code: "invalid_params" }),
      );
    }
    // L'id d'un panneau d'un autre plugin n'est pas à lui : même refus.
    const lonely = { ...other, contributes: { panels: [] } };
    expect(() => ownPanel(lonely, { id: "atelier" })).toThrow(
      expect.objectContaining({ code: "invalid_params" }),
    );
  });

  it("annoncent l'ouverture et la fermeture d'un panneau aux iframes de son plugin", () => {
    const list = [trackine, other];
    const closed = { open: false, tab: "media" };
    const none = openPanels(null, closed, list);
    const onStage = openPanels({ extension: "genez.trackine", panel: "atelier" }, closed, list);
    expect(panelChanges(none, onStage)).toEqual([
      { extension: "genez.trackine", panel: "atelier", open: true },
    ]);
    // Le second remplace le premier : fermeture de l'un, puis ouverture de l'autre.
    const replaced = openPanels({ extension: "genez.autre", panel: "atelier" }, closed, list);
    expect(panelChanges(onStage, replaced)).toEqual([
      { extension: "genez.trackine", panel: "atelier", open: false },
      { extension: "genez.autre", panel: "atelier", open: true },
    ]);
    // L'onglet d'un plugin dans la bibliothèque compte aussi.
    const tab = openPanels(null, { open: true, tab: "plugin:genez.trackine:points" }, list);
    expect(panelChanges(none, tab)).toEqual([
      { extension: "genez.trackine", panel: "points", open: true },
    ]);
    // Plugin désactivé : son panneau se ferme.
    expect(
      panelChanges(
        onStage,
        openPanels({ extension: "genez.trackine", panel: "atelier" }, closed, [
          plugin("genez.trackine", false),
        ]),
      ),
    ).toEqual([{ extension: "genez.trackine", panel: "atelier", open: false }]);
  });
});
