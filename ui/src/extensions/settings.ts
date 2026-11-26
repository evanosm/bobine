import type { SettingContribution } from "../bindings";
import { createStore } from "../lib/store";

/**
 * Réglages d'un plugin (déclarés dans son manifeste, `contributes.settings`) : valeurs de cet
 * utilisateur, gardées dans le navigateur de l'app (comme le thème ou la langue). Une valeur
 * absente ou d'un mauvais type retombe sur la valeur par défaut du manifeste : le plugin reçoit
 * toujours un réglage valide.
 */
type Values = Record<string, unknown>;

/** Change à chaque écriture : le dialogue se redessine, l'hôte prévient le plugin. */
export const settingsVersion = createStore(0);

function key(id: string): string {
  return `bobine.ext.${id}.settings`;
}

export function readSettings(id: string): Values {
  try {
    const raw = localStorage.getItem(key(id));
    const parsed: unknown = raw ? JSON.parse(raw) : {};
    return typeof parsed === "object" && parsed !== null ? (parsed as Values) : {};
  } catch {
    return {};
  }
}

/** Valeur effective d'un réglage : celle enregistrée si elle convient, sinon celle par défaut. */
export function settingValue(setting: SettingContribution, saved: Values): unknown {
  const v = saved[setting.id];
  switch (setting.type) {
    case "toggle":
      return typeof v === "boolean" ? v : setting.default;
    case "number":
      // Les `f64` de Rust arrivent en `number | null` (NaN sérialisé en null) : bornes larges alors.
      return typeof v === "number" &&
        Number.isFinite(v) &&
        v >= (setting.min ?? -Infinity) &&
        v <= (setting.max ?? Infinity)
        ? v
        : setting.default;
    case "choice":
      return typeof v === "string" && setting.choices.includes(v) ? v : setting.default;
    case "text":
      return typeof v === "string" ? v.slice(0, 500) : setting.default;
  }
}

/** Tous les réglages d'un plugin, valeurs effectives. */
export function effectiveSettings(id: string, settings: SettingContribution[]): Values {
  const saved = readSettings(id);
  const out: Values = {};
  for (const s of settings) out[s.id] = settingValue(s, saved);
  return out;
}

export function writeSetting(id: string, setting: string, value: unknown): void {
  try {
    localStorage.setItem(key(id), JSON.stringify({ ...readSettings(id), [setting]: value }));
  } catch {
    // stockage indisponible : le réglage vaut pour la session seulement (rien à faire de plus)
  }
  settingsVersion.set((n) => n + 1);
}
