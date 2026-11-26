import { pref, prefsStore } from "../settings/prefs";

/**
 * Densité de l'interface (ambiance du 2026-11-24) : « aérée » par défaut, « compacte » sur
 * demande (réglage `general.density`). Posée sur `<html data-density="…">` ; `tokens.css`
 * redéfinit les mêmes tokens (texte, lignes, gouttières, rayons) pour `compact`.
 */
export type Density = "airy" | "compact";

export function densityOf(value: unknown): Density {
  return value === "compact" ? "compact" : "airy";
}

function apply(): void {
  const density = densityOf(pref<string>("general.density"));
  if (document.documentElement.dataset.density !== density)
    document.documentElement.dataset.density = density;
}

/** À appeler une fois au démarrage, avant le premier rendu (comme `initTheme`). */
export function initDensity(): void {
  if (typeof document === "undefined") return;
  apply();
  prefsStore.subscribe(apply);
}
