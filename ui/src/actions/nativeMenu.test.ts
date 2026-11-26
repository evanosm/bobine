import { afterEach, describe, expect, it } from "vitest";
import type { NativeMenuItem } from "../bindings";
import { tk } from "../i18n";
import { homeStore } from "../state/home";
import { buildNativeMenu, MENU_SPEC, onNativeMenuAction, toAccelerator } from "./nativeMenu";
import { type Action, registerActions } from "./registry";
import { type Bindings, bindingsStore } from "./shortcuts";

function flatten(items: NativeMenuItem[]): NativeMenuItem[] {
  return items.flatMap((item) => (item.kind === "submenu" ? [item, ...flatten(item.items)] : item));
}

function findAction(id: string) {
  const all = buildNativeMenu().menus.flatMap((menu) => flatten(menu.items));
  return all.find((item) => item.kind === "action" && item.id === id);
}

let cleanups: (() => void)[] = [];
const initialBindings = bindingsStore.get();

function register(list: Action[], bindings: Bindings = {}) {
  cleanups.push(registerActions(list));
  bindingsStore.set({ ...initialBindings, ...bindings });
}

afterEach(() => {
  for (const stop of cleanups) stop();
  cleanups = [];
  bindingsStore.set(initialBindings);
  homeStore.set(false);
});

describe("raccourcis affichés dans le menu natif", () => {
  it("traduit les combinaisons avec ⌘ dans le format de Tauri", () => {
    expect(toAccelerator("mod+shift+z")).toBe("CmdOrCtrl+Shift+Z");
    expect(toAccelerator("mod+=")).toBe("CmdOrCtrl+Equal");
    expect(toAccelerator("mod+,")).toBe("CmdOrCtrl+Comma");
    expect(toAccelerator("mod+enter")).toBe("CmdOrCtrl+Enter");
    expect(toAccelerator("mod+code:digit1")).toBe("CmdOrCtrl+1");
    expect(toAccelerator("mod+alt+shift+arrowleft")).toBe("CmdOrCtrl+Alt+Shift+ArrowLeft");
    expect(toAccelerator("mod+shift+f9")).toBe("CmdOrCtrl+Shift+F9");
  });

  it("laisse au clavier de l'UI les touches sans ⌘ et celles qu'il ne sait pas nommer", () => {
    expect(toAccelerator("space")).toBeNull();
    expect(toAccelerator("shift+delete")).toBeNull();
    expect(toAccelerator("alt+code:digit1")).toBeNull();
    expect(toAccelerator("mod+<")).toBeNull();
  });
});

describe("menu natif généré depuis le registre", () => {
  it("reprend le libellé, le raccourci, l'état grisé et la coche de chaque action", () => {
    register(
      [
        { id: "edit.undo", labelKey: "actions.edit.undo", group: "edit", run: () => {} },
        {
          id: "timeline.snapping",
          labelKey: "actions.timeline.snapping",
          group: "timeline",
          run: () => {},
          enabled: () => false,
          checked: () => true,
          toggle: true,
        },
      ],
      { "edit.undo": ["mod+z"] },
    );
    expect(findAction("edit.undo")).toMatchObject({
      accelerator: "CmdOrCtrl+Z",
      enabled: true,
      checked: null,
    });
    expect(findAction("timeline.snapping")).toMatchObject({ enabled: false, checked: true });
  });

  it("un geste en deux temps (Ctrl+< de l'agent) n'a pas de raccourci au menu", () => {
    register(
      [
        {
          id: "ai.agent",
          labelKey: "actions.ai.agent",
          group: "ai",
          run: () => {},
          keyDown: () => {},
          keyUp: () => {},
        },
      ],
      { "ai.agent": ["mod+k"] },
    );
    expect(findAction("ai.agent")).toMatchObject({ accelerator: null });
  });

  it("un préfixe prend toutes les actions enregistrées, les layouts par exemple", () => {
    register([
      { id: "workspace.editing", labelKey: "app.name", group: "window", run: () => {} },
      { id: "workspace.color", labelKey: "app.name", group: "window", run: () => {} },
    ]);
    expect(findAction("workspace.editing")).toBeDefined();
    expect(findAction("workspace.color")).toBeDefined();
  });

  it("une action absente disparaît sans laisser de séparateur orphelin ni de sous-menu vide", () => {
    for (const menu of buildNativeMenu().menus) {
      const lists = [
        menu.items,
        ...flatten(menu.items).flatMap((i) => (i.kind === "submenu" ? [i.items] : [])),
      ];
      for (const items of lists) {
        expect(items[0]?.kind).not.toBe("separator");
        expect(items.at(-1)?.kind).not.toBe("separator");
        items.forEach((item, index) => {
          if (item.kind === "separator") expect(items[index + 1]?.kind).not.toBe("separator");
        });
      }
      for (const item of flatten(menu.items)) {
        if (item.kind === "submenu") expect(item.items.length).toBeGreaterThan(0);
      }
    }
  });

  it("suit l'ordre des menus de macOS, avec Fenêtre et Aide reconnus par le système", () => {
    const menus = buildNativeMenu().menus;
    const keys = [
      "app.name",
      "menu.file",
      "menu.edit",
      "menu.view",
      "menu.clip",
      "menu.markers",
      "menu.add",
      "menu.ai",
      "menu.plugins",
      "menu.window",
      "menu.help",
    ];
    expect(menus.map((m) => m.label)).toEqual(keys.map((key) => tk(key)));
    expect(menus.find((m) => m.label === tk("menu.window"))?.role).toBe("window");
    expect(menus.at(-1)?.role).toBe("help");
  });

  it("langue, thème, mises à jour et animation d'export ne sont plus dans les menus", () => {
    const ids: string[] = [];
    const walk = (entries: (typeof MENU_SPEC)[number]["items"]) => {
      for (const entry of entries) {
        if (typeof entry === "string") ids.push(entry);
        else if ("items" in entry) walk(entry.items);
        else if ("prefix" in entry) ids.push(entry.prefix);
      }
    };
    for (const menu of MENU_SPEC) walk(menu.items);
    for (const gone of [
      "view.language.",
      "file.themeDark",
      "file.checkUpdates",
      "file.exportCelebration",
    ]) {
      expect(ids, gone).not.toContain(gone);
    }
  });

  it("une action n'apparaît qu'une fois dans tout le menu", () => {
    const ids: string[] = [];
    const walk = (entries: (typeof MENU_SPEC)[number]["items"]) => {
      for (const entry of entries) {
        if (typeof entry === "string") {
          if (entry !== "-") ids.push(entry);
        } else if ("items" in entry) walk(entry.items);
      }
    };
    for (const menu of MENU_SPEC) walk(menu.items);
    expect(new Set(ids).size).toBe(ids.length);
  });

  it("sur l'écran d'accueil, seules les actions de fichier et d'aide restent actives", () => {
    register([
      { id: "file.new", labelKey: "actions.file.new", group: "file", run: () => {} },
      { id: "edit.undo", labelKey: "actions.edit.undo", group: "edit", run: () => {} },
    ]);
    homeStore.set(true);
    expect(findAction("file.new")).toMatchObject({ enabled: true });
    expect(findAction("edit.undo")).toMatchObject({ enabled: false });
  });
});

describe("clic dans le menu natif", () => {
  it("exécute l'action du registre", () => {
    let runs = 0;
    register([
      { id: "file.save", labelKey: "actions.file.save", group: "file", run: () => runs++ },
    ]);
    onNativeMenuAction("file.save");
    expect(runs).toBe(1);
  });

  it("n'exécute ni une action grisée ni une action interdite sur l'écran d'accueil", () => {
    let runs = 0;
    register([
      {
        id: "file.save",
        labelKey: "actions.file.save",
        group: "file",
        run: () => runs++,
        enabled: () => false,
      },
      { id: "edit.delete", labelKey: "actions.edit.delete", group: "edit", run: () => runs++ },
    ]);
    homeStore.set(true);
    onNativeMenuAction("file.save");
    onNativeMenuAction("edit.delete");
    expect(runs).toBe(0);
  });
});
