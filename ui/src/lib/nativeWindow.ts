import { IS_MAC } from "../actions/shortcuts";
import { commands } from "../bindings";
import { resolvedThemeStore } from "../styles/theme";

/**
 * Fenêtre principale sous macOS (refonte UI, lot 6) : son apparence (feux, menus, barres de
 * défilement) et son fond suivent le thème de l'UI. Cachée au lancement (`visible: false` dans
 * `tauri.macos.conf.json`), elle est montrée par `main.tsx` dès que le script charge, sur le fond
 * noir du logo de lancement ; l'appel d'ici n'est qu'un filet. À appeler une fois, après le
 * premier rendu de la fenêtre principale.
 */
export function startNativeWindow(): () => void {
  if (!IS_MAC) return () => {};
  const applyTheme = () =>
    commands.setWindowTheme(resolvedThemeStore.get() === "dark").catch(() => {});
  // Le fond au bon ton AVANT d'afficher la fenêtre ; affichée même si le thème échoue.
  void applyTheme().finally(() => commands.showMainWindow());
  return resolvedThemeStore.subscribe(() => void applyTheme());
}
