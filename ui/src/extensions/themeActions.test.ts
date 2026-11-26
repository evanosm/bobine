import { describe, expect, it } from "vitest";
import { actionLabel } from "../actions/registry";
import type { ExtensionKind, ExtensionView } from "../bindings";
import { categoryOf } from "../components/palette/categories";
import i18n from "../i18n";
import { activeThemeId, installedThemes, localizedName } from "./extensions";
import { BOBINE_THEME_ACTION, FIND_THEMES_ACTION, themeActions } from "./themeActions";

function view(
  id: string,
  kind: ExtensionKind,
  { enabled = false, supported = true }: { enabled?: boolean; supported?: boolean } = {},
): ExtensionView {
  return {
    extension: {
      id,
      kind,
      version: "1.0.0",
      name: { fr: `Nom ${id}`, en: `Name ${id}` },
      enabled,
      source: { type: "file" },
      permissions: [],
    },
    supported,
    has_main: false,
    ui: null,
    icon: null,
    contributes: {},
  };
}

describe("actions de thème (Ctrl+K)", () => {
  const list = [
    view("genez.rose", "theme"),
    view("genez.sauge", "theme", { enabled: true }),
    view("a.future", "theme", { supported: false }),
    view("genez.repere", "plugin", { enabled: true }),
  ];

  it("proposent Bobine, chaque thème installé et compatible, puis « Trouver des thèmes… »", () => {
    expect(themeActions(() => list).map((a) => a.id)).toEqual([
      BOBINE_THEME_ACTION,
      "theme.palette.genez.rose",
      "theme.palette.genez.sauge",
      FIND_THEMES_ACTION,
    ]);
  });

  it("un thème incompatible avec cette version de Bobine n'est pas proposé", () => {
    expect(installedThemes(list).map((v) => v.extension.id)).not.toContain("a.future");
    expect(themeActions(() => list).some((a) => a.id.includes("a.future"))).toBe(false);
  });

  it("cochent le thème actif seulement, Bobine quand aucun thème n'est activé", () => {
    const checked = (l: ExtensionView[]) =>
      themeActions(() => l)
        .filter((a) => a.checked?.())
        .map((a) => a.id);
    expect(checked(list)).toEqual(["theme.palette.genez.sauge"]);
    const none = list.map((v) =>
      v.extension.kind === "theme" ? { ...v, extension: { ...v.extension, enabled: false } } : v,
    );
    expect(activeThemeId(none)).toBeNull();
    expect(checked(none)).toEqual([BOBINE_THEME_ACTION]);
    // Un thème activé mais trop récent n'est pas appliqué par Rust : c'est Bobine qu'on voit.
    const future = none.map((v) =>
      v.extension.id === "a.future" ? { ...v, extension: { ...v.extension, enabled: true } } : v,
    );
    expect(checked(future)).toEqual([BOBINE_THEME_ACTION]);
  });

  it("choisir une action passe l'id du thème, null pour Bobine", () => {
    const chosen: (string | null)[] = [];
    const actions = themeActions(
      () => list,
      (id) => chosen.push(id),
    );
    for (const action of actions.slice(0, 2)) action.run();
    expect(chosen).toEqual([null, "genez.rose"]);
  });

  it("ont un nom localisé et vivent dans les préférences de la palette", () => {
    const [bobine, rose] = themeActions(() => list);
    const label = (name: string) => i18n.t("actions.theme.palette", { name });
    expect(bobine && actionLabel(bobine)).toBe(label(i18n.t("settings.theme.bobine")));
    expect(rose && actionLabel(rose)).toBe(label(localizedName(list[0]?.extension.name)));
    expect(rose && actionLabel(rose)).toMatch(/genez\.rose/);
    for (const action of themeActions(() => list)) expect(categoryOf(action)).toBe("preferences");
  });
});
