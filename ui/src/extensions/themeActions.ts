import { type Action, registerActions } from "../actions/registry";
import type { ExtensionView } from "../bindings";
import { closeSettings } from "../components/settings/settingsStore";
import {
  activeThemeId,
  chooseTheme,
  extensionsStore,
  installedThemes,
  localizedName,
  openExtensions,
} from "./extensions";

/**
 * Le sélecteur de thème dans la palette (Ctrl+K) : « Thème : Bobine », un « Thème : <nom> » par
 * thème installé et compatible (coche sur l'actif), et « Trouver des thèmes… ». La liste suit les
 * extensions installées, comme les commandes des plugins (`pluginHost.ts`). Les modes sombre,
 * clair et système restent les actions `file.theme*` (`useAppActions.ts`).
 */
export const BOBINE_THEME_ACTION = "theme.bobine";
export const FIND_THEMES_ACTION = "theme.find";

/** Ouvre le catalogue filtré sur les thèmes (et ferme les Réglages, qui le couvriraient). */
export function findThemes(): void {
  closeSettings();
  openExtensions("browse", "theme");
}

export function themeActions(
  list: () => ExtensionView[],
  choose: (id: string | null) => void = (id) => void chooseTheme(id),
): Action[] {
  const isActive = (id: string | null) => () => activeThemeId(list()) === id;
  return [
    {
      id: BOBINE_THEME_ACTION,
      labelKey: "actions.theme.palette",
      labelValues: { nameKey: "settings.theme.bobine" },
      group: "view",
      run: () => choose(null),
      checked: isActive(null),
    },
    ...installedThemes(list()).map(
      (view): Action => ({
        id: `theme.palette.${view.extension.id}`,
        labelKey: "actions.theme.palette",
        labelValues: { name: localizedName(view.extension.name) },
        group: "view",
        run: () => choose(view.extension.id),
        checked: isActive(view.extension.id),
      }),
    ),
    { id: FIND_THEMES_ACTION, labelKey: "actions.theme.find", group: "view", run: findThemes },
  ];
}

let unregister: (() => void) | null = null;
let registered = "";

/** Enregistre les actions de thème et les refait quand la liste des thèmes installés change. */
export function startThemeActions(): void {
  const sync = () => {
    // Nom compris : un thème mis à jour peut changer de nom.
    const key = installedThemes(extensionsStore.get())
      .map((v) => `${v.extension.id}:${localizedName(v.extension.name)}`)
      .join("|");
    if (unregister && key === registered) return;
    unregister?.();
    registered = key;
    unregister = registerActions(themeActions(extensionsStore.get));
  };
  extensionsStore.subscribe(sync);
  sync();
}
