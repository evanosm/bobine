import { describe, expect, it } from "vitest";
import type { ExtensionView } from "../bindings";
import { pluginMenuActions, pluginPanels } from "./panels";

function view(enabled: boolean, ui: string | null): ExtensionView {
  return {
    extension: {
      id: "genez.repere",
      kind: "plugin",
      version: "1.0.0",
      name: { fr: "Repère", en: "Marker" },
      enabled,
      source: { type: "file" },
      permissions: [],
    },
    supported: true,
    has_main: true,
    ui,
    contributes: { panels: [{ id: "list", title: { en: "Markers" }, where: "library" }] },
  };
}

describe("panneaux de plugin", () => {
  it("donnent un onglet par panneau d'un plugin activé qui a une page d'interface", () => {
    expect(pluginPanels([view(true, "dist/panel.html")])).toEqual([
      {
        tab: "plugin:genez.repere:list",
        extension: "genez.repere",
        panel: "list",
        title: "Markers",
        ui: "dist/panel.html",
      },
    ]);
  });

  it("ignorent un plugin désactivé ou sans page d'interface", () => {
    expect(pluginPanels([view(false, "dist/panel.html")])).toEqual([]);
    expect(pluginPanels([view(true, null)])).toEqual([]);
  });
});

describe("menus contextuels des plugins", () => {
  it("listent les commandes déclarées pour ce menu, seulement si le plugin est activé", () => {
    const on = view(true, null);
    on.contributes = { menus: { clip: ["mark"], timeline: ["other"] } };
    expect(pluginMenuActions([on], "clip")).toEqual(["plugin.genez.repere.mark"]);
    expect(pluginMenuActions([on], "timeline")).toEqual(["plugin.genez.repere.other"]);
    const off = view(false, null);
    off.contributes = { menus: { clip: ["mark"] } };
    expect(pluginMenuActions([off], "clip")).toEqual([]);
  });
});
