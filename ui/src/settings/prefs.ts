import { createStore, useStoreSelector } from "../lib/store";
import { ALL_PREF_DEFS } from "./defs";

/**
 * Préférences de l'utilisateur (audit du 2026-11-24) : « simple par défaut, tout réglable
 * si on pousse ». Chaque réglage est DÉCLARÉ une fois (`defs/<domaine>.ts`) avec son
 * niveau ; la fenêtre Réglages les affiche tous, le code les lit par `pref` / `usePref`.
 * Stockage local à la machine (localStorage), jamais dans le projet.
 */

export type PrefLevel = "essential" | "advanced" | "expert";

/** Rubrique de la fenêtre Réglages (ordre d'affichage = ordre de ce tableau). */
export const PREF_SECTIONS = [
  "general",
  "appearance",
  "editing",
  "playback",
  "audio",
  "agent",
] as const;
export type PrefSection = (typeof PREF_SECTIONS)[number];

/** Groupe titré dans une rubrique (ordre d'affichage = ordre de ce tableau), libellé `settings.groups.*`. */
export const PREF_GROUPS = [
  "backups",
  "interface",
  "timeline",
  "animation",
  "playback",
  "media",
  "audio",
  "agent",
] as const;
export type PrefGroup = (typeof PREF_GROUPS)[number];

type Common = {
  /** Clé stable, `domaine.nom` (ex. `editing.deleteCloses`), indépendante de la rubrique affichée. */
  key: string;
  section: PrefSection;
  group: PrefGroup;
  level: PrefLevel;
  /** Libellé : clé i18n (passée par `tk`). Aide facultative : `<labelKey>Hint`. */
  labelKey: string;
};

export type PrefDef =
  | (Common & { type: "boolean"; default: boolean })
  | (Common & {
      type: "number";
      default: number;
      min: number;
      max: number;
      step?: number;
      unitKey?: string;
    })
  | (Common & {
      type: "choice";
      default: string;
      choices: readonly { value: string; labelKey: string }[];
    });

export type PrefValue = boolean | number | string;

const PREFIX = "bobine.pref.";

const defsByKey = new Map<string, PrefDef>(ALL_PREF_DEFS.map((def) => [def.key, def]));

function valid(def: PrefDef, value: unknown): value is PrefValue {
  if (def.type === "boolean") return typeof value === "boolean";
  if (def.type === "number")
    return typeof value === "number" && value >= def.min && value <= def.max;
  return typeof value === "string" && def.choices.some((choice) => choice.value === value);
}

function readAll(): Record<string, PrefValue> {
  const values: Record<string, PrefValue> = {};
  for (const def of ALL_PREF_DEFS) {
    values[def.key] = def.default;
    try {
      const raw = localStorage.getItem(PREFIX + def.key);
      if (raw === null) continue;
      const parsed: unknown = JSON.parse(raw);
      if (valid(def, parsed)) values[def.key] = parsed;
    } catch {
      // Stockage indisponible ou valeur abîmée : le défaut.
    }
  }
  return values;
}

export const prefsStore = createStore<Record<string, PrefValue>>(readAll());

export function prefDef(key: string): PrefDef | undefined {
  return defsByKey.get(key);
}

/** Valeur courante (le défaut déclaré si l'utilisateur n'a rien choisi). */
export function pref<T extends PrefValue>(key: string): T {
  return prefsStore.get()[key] as T;
}

export function setPref(key: string, value: PrefValue): void {
  const def = defsByKey.get(key);
  if (!def || !valid(def, value)) return;
  prefsStore.set((current) => ({ ...current, [key]: value }));
  try {
    localStorage.setItem(PREFIX + key, JSON.stringify(value));
  } catch {
    // Confort seulement : la valeur vaut pour la session.
  }
}

/** Remet un réglage (ou une rubrique entière) à sa valeur par défaut. */
export function resetPrefs(section?: PrefSection): void {
  for (const def of ALL_PREF_DEFS) {
    if (section && def.section !== section) continue;
    setPref(def.key, def.default);
  }
}

/** Lit un réglage dans un composant React (re-rendu quand il change). */
export function usePref<T extends PrefValue>(key: string): T {
  return useStoreSelector(prefsStore, (values) => values[key]) as T;
}
