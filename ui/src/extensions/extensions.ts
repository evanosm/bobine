import { open } from "@tauri-apps/plugin-dialog";
import {
  commands,
  type ExtensionKind,
  type ExtensionPreview,
  type Theme as ExtensionTheme,
  type ExtensionView,
  events,
  type Listing,
} from "../bindings";
import i18n, { tk } from "../i18n";
import { activeChrome, showLibraryTab } from "../layout/store";
import { reportIpcError } from "../lib/ipc";
import { notify } from "../lib/notifications";
import { createStore } from "../lib/store";
import { notifyThemeChanged, resolvedThemeStore } from "../styles/theme";
import { contrastRatio } from "./contrast";

/**
 * Extensions installées (plugins, thèmes, skills : `docs/plugins/plan-v1.md`, lot P1). Le registre
 * vit dans Rust (`crates/app/src/extensions.rs`) ; l'UI suit `ExtensionsChanged`, applique le
 * thème actif et ouvre les dialogues « Mes extensions » et « Installer ».
 */
export const extensionsStore = createStore<ExtensionView[]>([]);

/** Dialogue « Mes extensions » ouvert. */
export const pluginsDialogStore = createStore(false);

/** Onglet du dialogue : extensions installées, ou catalogue de la marketplace. */
export const pluginsTabStore = createStore<"installed" | "browse">("browse");

/** Sorte d'extension montrée par le catalogue (« Trouver des skills… » de Bob, « Trouver des thèmes… »). */
export const browseKindStore = createStore<"all" | ExtensionKind>("all");

/**
 * Installation en attente de confirmation (ce que le paquet demande, montré avant) : depuis un
 * fichier ou un dossier (`path`), ou depuis la marketplace (`marketplace`, paquet déjà téléchargé
 * et vérifié par Rust).
 */
export const installStore = createStore<
  | { source: "file"; path: string; dev: boolean; preview: ExtensionPreview }
  | { source: "marketplace"; preview: ExtensionPreview }
  | null
>(null);

/** Mises à jour disponibles sur la marketplace (id → version). */
export const updatesStore = createStore<Record<string, string>>({});

/** Tokens des thèmes installés (id → thème), pour les vignettes du sélecteur, activés ou non. */
export const themeTokensStore = createStore<Record<string, ExtensionTheme>>({});

/** Thèmes de la marketplace pas encore installés (Réglages > Général), lus une fois par session. */
export const marketplaceThemesStore = createStore<Listing[] | null>(null);

let started = false;
let theme: ExtensionTheme | null = null;

export function startExtensionsSync(): void {
  if (started) return;
  started = true;
  void refresh().then(checkUpdates);
  void events.extensionsChanged.listen(() => void refresh().then(checkUpdates));
  resolvedThemeStore.subscribe(() => applyTheme(theme));
}

async function refresh(): Promise<void> {
  try {
    const list = await commands.listExtensions();
    extensionsStore.set(list);
    applyTheme(await commands.activeTheme());
    await loadThemeTokens(list);
  } catch (error) {
    reportIpcError(error);
  }
}

/** Tokens de chaque thème installé et compatible (relus après une installation ou une mise à jour). */
async function loadThemeTokens(list: ExtensionView[]): Promise<void> {
  const next: Record<string, ExtensionTheme> = {};
  for (const view of installedThemes(list)) {
    const tokens = await commands.extensionTheme(view.extension.id);
    if (tokens) next[view.extension.id] = tokens;
  }
  themeTokensStore.set(next);
}

/** Thèmes installés que cette version de Bobine sait charger, dans l'ordre du registre. */
export function installedThemes(list: ExtensionView[]): ExtensionView[] {
  return list.filter((e) => e.extension.kind === "theme" && e.supported);
}

/**
 * Le thème appliqué, comme `Registry::active_theme` : le premier thème activé, s'il est compatible ;
 * `null` = Bobine (aucun thème, ou un thème activé trop récent pour cette version).
 */
export function activeThemeId(list: ExtensionView[]): string | null {
  const enabled = list.find((e) => e.extension.kind === "theme" && e.extension.enabled);
  return enabled?.supported ? enabled.extension.id : null;
}

/**
 * Choisit le thème (`null` = Bobine) : un seul actif. Appliqué TOUT DE SUITE avec les tokens déjà
 * lus (la coche et les couleurs n’attendent pas Rust), puis enregistré ; `ExtensionsChanged`
 * confirme avec les mêmes valeurs, sans clignotement.
 */
export async function chooseTheme(id: string | null): Promise<void> {
  const list = extensionsStore.get();
  if (activeThemeId(list) === id) return;
  const tokens = id ? themeTokensStore.get()[id] : null;
  if (tokens !== undefined) applyTheme(tokens);
  extensionsStore.set(
    list.map((e) =>
      e.extension.kind === "theme"
        ? { ...e, extension: { ...e.extension, enabled: e.extension.id === id } }
        : e,
    ),
  );
  try {
    if (id) await commands.setExtensionEnabled(id, true);
    else
      for (const e of list)
        if (e.extension.kind === "theme" && e.extension.enabled)
          await commands.setExtensionEnabled(e.extension.id, false);
  } catch (error) {
    notify("error", extensionError(error));
    await refresh();
  }
}

/** Thèmes du catalogue pas encore installés. Silencieux hors ligne : la liste reste vide. */
export async function loadMarketplaceThemes(): Promise<void> {
  if (marketplaceThemesStore.get() !== null) return;
  try {
    marketplaceThemesStore.set(await commands.marketplaceSearch("", "theme"));
  } catch {
    marketplaceThemesStore.set([]);
  }
}

/** Mises à jour des extensions installées : silencieux sans réseau ou sans marketplace. */
async function checkUpdates(): Promise<void> {
  try {
    const list = await commands.marketplaceUpdates();
    updatesStore.set(Object.fromEntries(list.map((u) => [u.id, u.version])));
  } catch {
    // Hors ligne ou build sans marketplace : rien à proposer, rien à dire.
  }
}

/** Extension du catalogue en cours de téléchargement (son bouton attend, ailleurs aussi). */
export const fetchingStore = createStore<string | null>(null);

/** « Ouvrir » une extension du catalogue : téléchargée et vérifiée, puis montrée avant installation. */
export async function fetchFromMarketplace(id: string, version: string): Promise<void> {
  if (fetchingStore.get() !== null) return;
  fetchingStore.set(id);
  try {
    const preview = await commands.marketplaceFetch(id, version);
    installStore.set({ source: "marketplace", preview });
  } catch (error) {
    notify("error", extensionError(error));
  } finally {
    fetchingStore.set(null);
  }
}

/** Ouvre le dialogue sur le catalogue (palette, menu Plugins). */
export function browseMarketplace(): void {
  openExtensions("browse");
}

/**
 * Ouvre les extensions sur l'onglet voulu : l'onglet Extensions de la bibliothèque quand l'écran en a
 * une (Montage), sinon le dialogue « Mes extensions » (écran d'export).
 */
export function openExtensions(
  tab: "installed" | "browse",
  kind: "all" | ExtensionKind = "all",
): void {
  pluginsTabStore.set(tab);
  browseKindStore.set(kind);
  if (activeChrome().library) showLibraryTab("extensions");
  else pluginsDialogStore.set(true);
}

/** Tokens posés par le thème actif sur `<html>`, retirés au changement de thème. */
let applied: string[] = [];

/**
 * Pose les tokens du thème pour le mode résolu (clair ou sombre). Un thème qui rend le texte
 * illisible (contraste texte / fond sous 4,5:1, WCAG AA) est retiré aussitôt, avec un message :
 * un thème ne doit jamais laisser l'utilisateur devant un écran qu'il ne peut plus lire.
 */
function applyTheme(next: ExtensionTheme | null): void {
  theme = next;
  const root = document.documentElement;
  for (const token of applied) root.style.removeProperty(token);
  applied = [];
  if (!next) {
    notifyThemeChanged();
    return;
  }
  const tokens = resolvedThemeStore.get() === "light" ? next.light : next.dark;
  for (const [token, value] of Object.entries(tokens ?? {})) {
    if (value === undefined) continue;
    root.style.setProperty(token, value);
    applied.push(token);
  }
  const ratio = contrastRatio("var(--color-fg)", "var(--color-bg)");
  if (ratio !== null && ratio < 4.5) {
    for (const token of applied) root.style.removeProperty(token);
    applied = [];
    notify("error", i18n.t("extensions.themeUnreadable"));
  }
  notifyThemeChanged();
}

/** « Installer depuis un fichier… » ou « Charger un dossier (développeur)… » : examine d'abord. */
export async function chooseAndInspect(dev: boolean): Promise<void> {
  const picked = await open(
    dev
      ? { directory: true, multiple: false }
      : {
          directory: false,
          multiple: false,
          filters: [{ name: i18n.t("extensions.fileType"), extensions: ["bobine-ext", "zip"] }],
        },
  );
  if (typeof picked !== "string") return;
  try {
    const preview = await commands.inspectExtension(picked, dev);
    installStore.set({ source: "file", path: picked, dev, preview });
  } catch (error) {
    notify("error", extensionError(error));
  }
}

export async function confirmInstall(): Promise<void> {
  const pending = installStore.get();
  if (!pending) return;
  installStore.set(null);
  try {
    const view =
      pending.source === "marketplace"
        ? await commands.marketplaceInstall(pending.preview.id, pending.preview.version)
        : await commands.installExtension(pending.path, pending.dev);
    notify("ok", i18n.t("extensions.installed", { name: localizedName(view.extension.name) }));
  } catch (error) {
    notify("error", extensionError(error));
  }
}

export async function setEnabled(id: string, enabled: boolean): Promise<void> {
  try {
    await commands.setExtensionEnabled(id, enabled);
  } catch (error) {
    notify("error", extensionError(error));
  }
}

export async function uninstall(id: string): Promise<void> {
  try {
    await commands.uninstallExtension(id);
  } catch (error) {
    notify("error", extensionError(error));
  }
}

/** Texte dans la langue de l'interface, sinon en anglais. */
export function localizedName(text: Partial<Record<string, string>> | undefined): string {
  return text?.[i18n.language.slice(0, 2)] ?? text?.en ?? "";
}

function hasCode(value: unknown): value is { code: string } {
  return typeof value === "object" && value !== null && "code" in value;
}

/** Code d'une erreur d'extension (`network` : marketplace injoignable), sinon `null`. */
export function extensionErrorCode(error: unknown): string | null {
  return hasCode(error) ? error.code : null;
}

/** Message traduit d'une erreur d'extension, avec le détail technique pour le développeur. */
export function extensionError(error: unknown): string {
  if (!hasCode(error)) return i18n.t("errors.unknown");
  const detail = "message" in error && typeof error.message === "string" ? error.message : "";
  const key = `extensions.errors.${error.code}`;
  const text = i18n.exists(key) ? tk(key) : i18n.t("errors.unknown");
  return detail ? `${text} (${detail})` : text;
}
