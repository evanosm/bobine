import { createStore } from "../lib/store";

/**
 * Thème de l'interface : sombre (défaut, la DA Bobine), clair, ou celui du système. Le thème
 * résolu est posé sur `<html data-theme="…">` ; `tokens.css` redéfinit les tokens sémantiques
 * pour `light`. Réglage par utilisateur, gardé dans le navigateur comme la langue.
 */
export const THEMES = ["dark", "light", "system"] as const;
export type Theme = (typeof THEMES)[number];
export type ResolvedTheme = "dark" | "light";

const STORAGE_KEY = "editor.theme";

function savedTheme(): Theme {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved === "dark" || saved === "light" || saved === "system") return saved;
  } catch {
    // stockage indisponible : thème par défaut
  }
  return "dark";
}

function systemPrefersLight(): boolean {
  return (
    typeof window !== "undefined" && window.matchMedia("(prefers-color-scheme: light)").matches
  );
}

export function resolveTheme(theme: Theme, prefersLight: boolean): ResolvedTheme {
  if (theme === "system") return prefersLight ? "light" : "dark";
  return theme;
}

/** Thème choisi par l'utilisateur. */
export const themeStore = createStore<Theme>(savedTheme());
/** Thème appliqué (le système résolu) : les dessins sur canvas et le fond wgpu le suivent. */
export const resolvedThemeStore = createStore<ResolvedTheme>(
  resolveTheme(themeStore.get(), systemPrefersLight()),
);

/**
 * Compteur des changements de couleurs : +1 quand le thème résolu change ET quand un thème de
 * plugin pose ou retire ses tokens sur `<html>` (le thème résolu, lui, ne bouge pas alors). Tout
 * dessin qui lit les variables CSS (canvas, fond wgpu) les relit à ce compteur, jamais à chaque image.
 */
export const themeVersionStore = createStore(0);

export function notifyThemeChanged(): void {
  themeVersionStore.set((n) => n + 1);
}

function apply(): void {
  const resolved = resolveTheme(themeStore.get(), systemPrefersLight());
  document.documentElement.dataset.theme = resolved;
  // Contrôles natifs (barres de défilement, champs) dans le bon ton.
  document.documentElement.style.colorScheme = resolved;
  if (resolvedThemeStore.get() !== resolved) resolvedThemeStore.set(resolved);
  notifyThemeChanged();
}

export function setTheme(theme: Theme): void {
  themeStore.set(theme);
  try {
    localStorage.setItem(STORAGE_KEY, theme);
  } catch {
    // pas grave : le thème ne sera simplement pas mémorisé
  }
  apply();
}

/** À appeler une fois au démarrage, avant le premier rendu. */
/** `capture` (développement) : thème imposé pour une capture, SANS l'enregistrer. */
export function initTheme(capture?: string): void {
  if (typeof document === "undefined") return;
  if (capture === "dark" || capture === "light" || capture === "system") themeStore.set(capture);
  apply();
  window.matchMedia("(prefers-color-scheme: light)").addEventListener("change", () => {
    if (themeStore.get() === "system") apply();
  });
  // Fenêtre de l'agent détachée (V2) : même stockage, elle suit le choix fait dans l'autre.
  window.addEventListener("storage", (e) => {
    if (e.key !== STORAGE_KEY) return;
    themeStore.set(savedTheme());
    apply();
  });
}
