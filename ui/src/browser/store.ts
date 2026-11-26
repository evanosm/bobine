import { open } from "@tauri-apps/plugin-dialog";
import { IS_MAC } from "../actions/shortcuts";
import {
  type BrowserError,
  type BrowserSnapshot_Serialize as BrowserSnapshot,
  type BrowserView_Serialize as BrowserView,
  commands,
  events,
  type Place_Serialize as Place,
} from "../bindings";
import i18n, { tk } from "../i18n";
import { closePanel, layoutStore, openPanel } from "../layout/store";
import { panelsIn } from "../layout/tree";
import { reportIpcError } from "../lib/ipc";
import { notify } from "../lib/notifications";
import { createStore } from "../lib/store";
import { DEFAULT_VIEW } from "./sortFilter";

/**
 * Panneau Fichiers (0.3, accès rapides) : emplacements et réglages, lus et écrits par Rust
 * (`browser.json`, config de l'utilisateur, jamais le projet). L'UI garde une copie ici.
 */
export const browserStore = createStore<BrowserSnapshot>({
  places: [],
  config: {
    version: 1,
    accesses: [],
    views: {},
    favorites: [],
    labels: {},
    preview_volume: 80,
  },
});

/** Couleurs proposées (mêmes ids que `rules::COLORS` en Rust, tokens `--color-tag-*`). */
export const TAG_COLORS = [
  "red",
  "orange",
  "yellow",
  "green",
  "teal",
  "blue",
  "purple",
  "gray",
] as const;
export type TagColor = (typeof TAG_COLORS)[number];

export function tagColor(color: string | null | undefined): string {
  const known = TAG_COLORS.find((c) => c === color) ?? "gray";
  return `var(--color-tag-${known})`;
}

/** Couleur proposée d'après le nom du dossier (bruitages en orange, musiques en violet…). */
export function suggestColor(name: string): TagColor {
  const text = name.toLowerCase();
  if (/sfx|bruit|foley|son|sound/.test(text)) return "orange";
  if (/musi|music|track|morceau/.test(text)) return "purple";
  if (/rush|tournage|footage|clip|vid/.test(text)) return "blue";
  if (/photo|image|img|pic/.test(text)) return "green";
  let hash = 0;
  for (const char of text) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  return TAG_COLORS[hash % (TAG_COLORS.length - 1)] ?? "gray";
}

// --- Panneaux personnalisés ----------------------------------------------------------------

export const BROWSER_PANEL_PREFIX = "browser:";

export function browserPanelId(accessId: string): string {
  return `${BROWSER_PANEL_PREFIX}${accessId}`;
}

/** Id de l'accès rapide d'un panneau `browser:<id>`, sinon `null`. */
export function accessOfPanel(panelId: string): string | null {
  return panelId.startsWith(BROWSER_PANEL_PREFIX)
    ? panelId.slice(BROWSER_PANEL_PREFIX.length)
    : null;
}

/** « Ouvrir dans un panneau » : l'accès rapide devient un panneau dockable. */
export function openAccessInPanel(accessId: string): void {
  openPanel(browserPanelId(accessId));
}

/** Panneau Fichiers de la bibliothèque, éventuellement sur un emplacement. */
export const libraryPlaceStore = createStore<string | null>(null);

export function showFilesPanel(placeId?: string): void {
  if (placeId) libraryPlaceStore.set(placeId);
  openPanel("files");
}

// --- Chargement ----------------------------------------------------------------------------

let started = false;
/** Réglages lus : avant, un panneau d'accès rapide ne peut pas savoir si son accès existe. */
export const browserLoaded = createStore(false);

export function startBrowserSync(): void {
  if (started) return;
  started = true;
  void commands
    .browserState()
    .then((snapshot) => {
      browserLoaded.set(true);
      browserStore.set(snapshot);
    })
    .catch(reportIpcError);
  void events.browserPlacesChanged.listen((event) => {
    browserStore.set((current) => ({ ...current, places: event.payload.places }));
  });
}

export function placeById(id: string | null | undefined): Place | undefined {
  return id ? browserStore.get().places.find((p) => p.id === id) : undefined;
}

/** Nom affiché d'un emplacement (les dossiers standards sont traduits). */
export function placeName(place: Place): string {
  if (place.standard) return tk(`browser.standard.${place.standard}`);
  return place.name;
}

export function viewFor(placeId: string): BrowserView {
  return browserStore.get().config.views[placeId] ?? DEFAULT_VIEW;
}

const viewTimers = new Map<string, ReturnType<typeof setTimeout>>();
let volumeTimer: ReturnType<typeof setTimeout> | null = null;

/** Change la vue d'un emplacement (tout de suite à l'écran, puis enregistré). */
export function setView(placeId: string, patch: Partial<BrowserView>): void {
  const next = { ...viewFor(placeId), ...patch };
  browserStore.set((s) => ({
    ...s,
    config: { ...s.config, views: { ...s.config.views, [placeId]: next } },
  }));
  // Un curseur (taille des vignettes) change la vue à chaque image : un seul envoi à la fin.
  const pending = viewTimers.get(placeId);
  if (pending) clearTimeout(pending);
  viewTimers.set(
    placeId,
    setTimeout(() => {
      viewTimers.delete(placeId);
      void commands.browserSetView(placeId, viewFor(placeId)).catch(() => {});
    }, 250),
  );
}

export function browserErrorKey(error: BrowserError | unknown): string {
  const code =
    typeof error === "object" && error !== null && "code" in error
      ? String((error as { code: unknown }).code)
      : "io";
  return `browser.errors.${code}`;
}

// --- Accès rapides -------------------------------------------------------------------------

/** Dossier à nommer (dialog « Ajouter un accès rapide »). */
export type AccessDraft = { path: string; id?: string; name: string; color: TagColor };
export const accessDraftStore = createStore<AccessDraft | null>(null);

function folderName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

/** Propose de nommer un dossier avant d'en faire un accès rapide. */
export function draftAccess(path: string): void {
  const name = folderName(path);
  accessDraftStore.set({ path, name, color: suggestColor(name) });
}

/** « Ajouter un dossier » : dialog natif, puis nom et couleur. */
export async function addFolderWithDialog(): Promise<void> {
  const picked = await open({ directory: true, multiple: false });
  if (typeof picked === "string") draftAccess(picked);
}

export async function saveDraft(draft: AccessDraft): Promise<void> {
  const before = new Set(browserStore.get().config.accesses.map((a) => a.id));
  try {
    const snapshot = draft.id
      ? await commands.browserUpdateAccess(draft.id, draft.name, draft.color)
      : await commands.browserAddAccess(draft.path, draft.name, draft.color);
    browserStore.set(snapshot);
    if (!draft.id) {
      const added = snapshot.config.accesses.find((a) => !before.has(a.id));
      if (added) showFilesPanel(added.id);
    }
  } catch (error) {
    notify("error", tk(browserErrorKey(error)));
  }
}

export function renameAccess(id: string): void {
  const access = browserStore.get().config.accesses.find((a) => a.id === id);
  if (!access) return;
  const color = TAG_COLORS.find((c) => c === access.color) ?? "gray";
  accessDraftStore.set({ path: access.path, id, name: access.name, color });
}

export async function removeAccess(id: string): Promise<void> {
  const panel = browserPanelId(id);
  if (panelsIn(layoutStore.get().current).includes(panel)) closePanel(panel);
  if (libraryPlaceStore.get() === id) libraryPlaceStore.set(null);
  browserStore.set(await commands.browserRemoveAccess(id));
}

export async function moveAccess(id: string, to: number): Promise<void> {
  browserStore.set(await commands.browserMoveAccess(id, Math.max(0, to)));
}

// --- Favoris et étiquettes -----------------------------------------------------------------

export async function setFavorite(paths: string[], favorite: boolean): Promise<void> {
  if (paths.length === 0) return;
  browserStore.set(await commands.browserSetFavorite(paths, favorite));
}

export async function setLabel(paths: string[], label: TagColor | null): Promise<void> {
  if (paths.length === 0) return;
  browserStore.set(await commands.browserSetLabel(paths, label));
}

export function setPreviewVolume(percent: number): void {
  const value = Math.round(Math.min(100, Math.max(0, percent)));
  browserStore.set((s) => ({ ...s, config: { ...s.config, preview_volume: value } }));
  if (volumeTimer) clearTimeout(volumeTimer);
  volumeTimer = setTimeout(
    () => void commands.browserSetPreviewVolume(value).catch(reportIpcError),
    40,
  );
}

export async function revealFile(path: string): Promise<void> {
  try {
    await commands.browserReveal(path);
  } catch (error) {
    notify("error", tk(browserErrorKey(error)));
  }
}

/** Libellé « Afficher dans le Finder » ou « dans l'Explorateur » selon le système. */
export function revealLabel(): string {
  if (IS_MAC) return i18n.t("browser.revealFinder");
  if (/Windows/.test(navigator.userAgent)) return i18n.t("browser.revealExplorer");
  return i18n.t("browser.revealFolder");
}
