import { open } from "@tauri-apps/plugin-dialog";
import {
  commands,
  type ExtensionPreview,
  type Theme as ExtensionTheme,
  type ExtensionView,
  events,
} from "../bindings";
import i18n, { tk } from "../i18n";
import { reportIpcError } from "../lib/ipc";
import { notify } from "../lib/notifications";
import { createStore } from "../lib/store";
import { resolvedThemeStore } from "../styles/theme";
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
export const pluginsTabStore = createStore<"installed" | "browse">("installed");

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
    extensionsStore.set(await commands.listExtensions());
    applyTheme(await commands.activeTheme());
  } catch (error) {
    reportIpcError(error);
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

/** « Ouvrir » une extension du catalogue : téléchargée et vérifiée, puis montrée avant installation. */
export async function fetchFromMarketplace(id: string, version: string): Promise<void> {
  try {
    const preview = await commands.marketplaceFetch(id, version);
    installStore.set({ source: "marketplace", preview });
  } catch (error) {
    notify("error", extensionError(error));
  }
}

/** Ouvre le dialogue sur le catalogue (palette, menu Plugins). */
export function browseMarketplace(): void {
  pluginsTabStore.set("browse");
  pluginsDialogStore.set(true);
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
  if (!next) return;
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

/** Message traduit d'une erreur d'extension, avec le détail technique pour le développeur. */
export function extensionError(error: unknown): string {
  if (!hasCode(error)) return i18n.t("errors.unknown");
  const detail = "message" in error && typeof error.message === "string" ? error.message : "";
  const key = `extensions.errors.${error.code}`;
  const text = i18n.exists(key) ? tk(key) : i18n.t("errors.unknown");
  return detail ? `${text} (${detail})` : text;
}
