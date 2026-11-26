import { PRESET_IDS, PRESETS, type PresetId } from "./shortcutPresets";
import {
  type Bindings,
  codeComboFromEvent,
  comboFromEvent,
  DEFAULT_BINDINGS,
  IS_MAC,
  mergeBindings,
} from "./shortcuts";

/**
 * Logique pure de l'éditeur de raccourcis (Réglages > Raccourcis, R-5) : capture d'une touche,
 * conflits, surcharges minimales, export et import JSON, préréglages.
 */

const MODIFIER_KEYS = new Set(["Control", "Meta", "Alt", "Shift", "AltGraph", "CapsLock"]);

/**
 * Combinaison tapée pendant la capture, `null` tant qu'on n'a appuyé que sur un modificateur.
 * Sous macOS, Option + symbole ou lettre ne donne pas la lettre : on enregistre alors la
 * POSITION de la touche (`alt+code:keyf`), la seule lecture fiable (voir `shortcuts.ts`).
 */
export function captureCombo(
  e: Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">,
): string | null {
  if (MODIFIER_KEYS.has(e.key)) return null;
  if (IS_MAC && e.altKey && !e.metaKey && !e.ctrlKey && e.key.length === 1) {
    if (!/[a-z0-9]/i.test(e.key)) return codeComboFromEvent(e);
  }
  return comboFromEvent(e);
}

/** Autres actions déjà liées à cette combinaison (pour signaler le conflit avant de l'écraser). */
export function conflictsFor(bindings: Bindings, actionId: string, combo: string): string[] {
  return Object.entries(bindings)
    .filter(([id, combos]) => id !== actionId && combos.includes(combo))
    .map(([id]) => id);
}

function same(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((combo, i) => combo === b[i]);
}

/** Surcharges après avoir donné ces combinaisons à une action ; rien si c'est le défaut. */
export function withActionCombos(
  overrides: Bindings,
  actionId: string,
  combos: string[],
): Bindings {
  const next = { ...overrides };
  if (same(combos, DEFAULT_BINDINGS[actionId] ?? [])) delete next[actionId];
  else next[actionId] = combos;
  return next;
}

/** Remet une action à son raccourci d'origine. */
export function withoutOverride(overrides: Bindings, actionId: string): Bindings {
  const next = { ...overrides };
  delete next[actionId];
  return next;
}

/**
 * Libère la combinaison chez les autres actions (« Réaffecter » après un conflit) : leur
 * raccourci actuel moins cette touche, écrit en surcharge.
 */
export function withComboFreed(
  overrides: Bindings,
  bindings: Bindings,
  actionId: string,
  combo: string,
): Bindings {
  let next = overrides;
  for (const id of conflictsFor(bindings, actionId, combo)) {
    next = withActionCombos(
      next,
      id,
      (bindings[id] ?? []).filter((c) => c !== combo),
    );
  }
  return next;
}

/** Texte du fichier d'export : les surcharges seules, lisibles et versionnables. */
export function exportShortcuts(overrides: Bindings): string {
  return JSON.stringify(overrides, null, 2);
}

/** Surcharges lues d'un fichier d'import ; `null` si ce n'est pas un objet action → touches. */
export function parseShortcuts(text: string): Bindings | null {
  try {
    const parsed: unknown = JSON.parse(text);
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return null;
    const bindings = mergeBindings({}, parsed);
    return Object.keys(bindings).length === Object.keys(parsed).length ? bindings : null;
  } catch {
    return null;
  }
}

/** Préréglage dont les surcharges sont EXACTEMENT celles de l'utilisateur, sinon `null` (sur mesure). */
export function activePreset(overrides: Bindings): PresetId | null {
  const keys = Object.keys(overrides);
  return (
    PRESET_IDS.find((id) => {
      const table = PRESETS[id];
      return (
        Object.keys(table).length === keys.length &&
        keys.every((key) => table[key] && same(table[key], overrides[key] ?? []))
      );
    }) ?? null
  );
}
