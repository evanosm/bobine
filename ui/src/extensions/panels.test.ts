import { describe, expect, it } from "vitest";
import type { ExtensionView } from "../bindings";
import { localizedName } from "./extensions";
import { pluginMenuGroups, pluginPanels } from "./panels";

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
    icon: null,
    contributes: { panels: [{ id: "list", title: { en: "Markers" }, where: "library" }] },
  };
}

describe("panneaux de plugin", () => {
  it("donnent un onglet par panneau d'un plugin activé qui a une page d'interface, avec son icône", () => {
    expect(pluginPanels([{ ...view(true, "dist/panel.html"), icon: "assets/icon.svg" }])).toEqual([
      {
        tab: "plugin:genez.repere:list",
        extension: "genez.repere",
        panel: "list",
        title: "Markers",
        icon: "assets/icon.svg",
        place: "library",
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
  it("rangent les commandes déclarées pour ces menus sous leur plugin, avec son icône", () => {
    const on = view(true, null);
    on.icon = "icon.svg";
    on.contributes = { menus: { clip: ["mark", "other"], timeline: ["other"] } };
    expect(pluginMenuGroups([on], ["clip", "timeline"])).toEqual([
      {
        extension: "genez.repere",
        name: localizedName(on.extension.name),
        icon: "icon.svg",
        actions: ["plugin.genez.repere.mark", "plugin.genez.repere.other"],
      },
    ]);
    expect(pluginMenuGroups([on], ["timeline"])[0]?.actions).toEqual(["plugin.genez.repere.other"]);
  });

  it("ignorent un plugin désactivé ou sans commande pour ces menus", () => {
    const off = view(false, null);
    off.contributes = { menus: { clip: ["mark"] } };
    expect(pluginMenuGroups([off], ["clip"])).toEqual([]);
    const elsewhere = view(true, null);
    elsewhere.contributes = { menus: { clip: ["mark"] } };
    expect(pluginMenuGroups([elsewhere], ["timeline"])).toEqual([]);
  });
});
