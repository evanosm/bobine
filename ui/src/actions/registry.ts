import { useEffect, useRef } from "react";
import { tk } from "../i18n";
import { createStore } from "../lib/store";
import { pref } from "../settings/prefs";

/**
 * Registre des actions de l'interface. Chaque action est déclarée UNE fois (id, libellé,
 * groupe, fonction) ; les raccourcis clavier, la palette de commandes (Ctrl/Cmd+K) et les
 * menus en dérivent. Même principe que les `CommandSpec` de FilmCraft : ajouter une action
 * la rend disponible partout sans autre code.
 *
 * Une action ne contient aucune logique métier : elle appelle `dispatch` (via `run`) ou change
 * de l'état d'affichage.
 */
export type ActionGroup =
  | "file"
  | "edit"
  | "timeline"
  | "playback"
  | "ai"
  | "view"
  | "window"
  | "plugins"
  | "help";

export type Action = {
  /** Id stable, en points : `timeline.cut`, `window.toggle.media`… Clé des raccourcis. */
  id: string;
  labelKey: string;
  /** Valeurs pour le libellé traduit (ex. nom du panneau). */
  labelValues?: Record<string, string> | undefined;
  group: ActionGroup;
  run: () => void;
  /** Action grisée dans la palette et ignorée par le clavier quand `false`. */
  enabled?: (() => boolean) | undefined;
  /** Coche (panneau ouvert, magnétisme actif…), affichée dans les menus et la palette. */
  checked?: (() => boolean) | undefined;
  /** Réglage activable (interrupteur dans les menus) ; sinon `checked` marque un choix exclusif. */
  toggle?: boolean | undefined;
  /**
   * Geste au clavier en deux temps (V2, `Ctrl+<` : appui bref, maintien, double appui) : le
   * clavier appelle `keyDown` à l'appui et `keyUp` au relâchement au lieu de `run`. Les menus
   * et la palette appellent toujours `run`.
   */
  keyDown?: (() => void) | undefined;
  keyUp?: (() => void) | undefined;
  /** Le raccourci marche aussi quand on écrit dans un champ (V2 : `Ctrl+<` replie l'agent). */
  whileTyping?: boolean | undefined;
};

const actions = new Map<string, Action>();
/** Change à chaque (dés)enregistrement : la palette et les menus se mettent à jour. */
export const actionsVersion = createStore(0);

export function registerActions(list: Action[]): () => void {
  for (const action of list) actions.set(action.id, action);
  actionsVersion.set((v) => v + 1);
  return () => {
    for (const action of list) {
      if (actions.get(action.id) === action) actions.delete(action.id);
    }
    actionsVersion.set((v) => v + 1);
  };
}

export function getAction(id: string): Action | undefined {
  return actions.get(id);
}

export function allActions(): Action[] {
  return [...actions.values()];
}

/** Outils de mesure : visibles en développement ou au niveau « Expert » seulement (R-3, audit du 2026-11-24). */
const EXPERT_ONLY_ACTIONS = new Set(["window.toggle.stats"]);

/** Action absente des menus et de la palette pour l'utilisateur courant. */
export function isHidden(id: string, dev: boolean = import.meta.env.DEV): boolean {
  if (!EXPERT_ONLY_ACTIONS.has(id)) return false;
  return !dev && pref<string>("general.detail") !== "expert";
}

export function isEnabled(action: Action): boolean {
  return action.enabled ? action.enabled() : true;
}

/** Exécute une action par son id (menus, palette, clavier). */
export function runAction(id: string): boolean {
  const action = actions.get(id);
  if (!action || !isEnabled(action)) return false;
  action.run();
  return true;
}

/**
 * Enregistre des actions pendant la vie d'un composant. Les fonctions sont relues à chaque
 * rendu (via une ref) : elles voient toujours l'état courant sans réenregistrement.
 */
export function useActions(list: Action[]): void {
  const latest = useRef(list);
  latest.current = list;
  // Libellé compris : un libellé qui suit un réglage (Suppr) se met à jour dans les menus.
  const ids = list.map((a) => `${a.id}:${a.labelKey}`).join("|");
  // biome-ignore lint/correctness/useExhaustiveDependencies: on ne réenregistre que si la liste d'ids change
  useEffect(() => {
    const proxies: Action[] = latest.current.map((action, index) => ({
      ...action,
      run: () => latest.current[index]?.run(),
      enabled: () => {
        const current = latest.current[index];
        return current?.enabled ? current.enabled() : true;
      },
      checked: action.checked ? () => latest.current[index]?.checked?.() ?? false : undefined,
      keyDown: action.keyDown ? () => latest.current[index]?.keyDown?.() : undefined,
      keyUp: action.keyUp ? () => latest.current[index]?.keyUp?.() : undefined,
    }));
    return registerActions(proxies);
  }, [ids]);
}

/** Libellé traduit d'une action. Les valeurs dont le nom finit par `Key` sont elles-mêmes
 * des clés à traduire (ex. `panelKey: "panels.media"` → `{{panel}}` = « Médias »). */
export function actionLabel(action: Action): string {
  const values: Record<string, string> = {};
  for (const [name, value] of Object.entries(action.labelValues ?? {})) {
    if (name.endsWith("Key")) values[name.slice(0, -3)] = tk(value);
    else values[name] = value;
  }
  return tk(action.labelKey, values);
}
