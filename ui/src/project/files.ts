import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { commands, type NewProjectSettings } from "../bindings";
import { rememberProject } from "../components/home/recents";
import i18n from "../i18n";
import { notify } from "../lib/notifications";
import { createStore, newId } from "../lib/store";
import { track } from "../lib/track";
import { whenMediaReady } from "../state/osDrop";
import { selectClips, selectMedia } from "../state/selection";
import { recoveryApi } from "./autosave";
import { run } from "./dispatch";
import { importPaths, importWithDialog } from "./importFiles";
import { placeMediaBatch, placeMediaCommands, sequenceEnd } from "./placement";
import { cancelProposal } from "./proposal";
import { sourceStore } from "./source";
import { activeSequence, projectStore } from "./useProject";

/**
 * Fichiers projet : nouveau, ouvrir, enregistrer (M3), et l'écran d'accueil (V1) qui les
 * rassemble. Chaque ouverture ou sauvegarde met à jour les projets récents.
 */
export const PROJECT_EXTENSION = "bobine";

export { homeStore, projectOpenedStore } from "../state/home";

import { homeStore, projectOpenedStore } from "../state/home";

/** L'accueil laisse la place au projet. */
export function leaveHome(): void {
  projectOpenedStore.set(true);
  homeStore.set(false);
}

/** Dialog « Nouveau projet », avec les fichiers déposés qui l'ont ouvert. */
export const newProjectStore = createStore<{ open: boolean; files: string[] }>({
  open: false,
  files: [],
});

export async function confirmDiscard(): Promise<boolean> {
  const status = projectStore.get().status;
  return (
    !status?.dirty ||
    (await ask(i18n.t("file.discardChanges"), {
      kind: "warning",
      // Sans libellés, la boîte native affiche « Yes / No » en anglais.
      okLabel: i18n.t("file.discardOk"),
      cancelLabel: i18n.t("dialogs.cancel"),
    }))
  );
}

/**
 * Le projet a été remplacé : sélection, moniteur source et proposition en attente repartent à
 * zéro (une proposition de l'ancien projet s'appliquerait au nouveau).
 */
function resetViewState(): void {
  cancelProposal();
  selectClips([]);
  selectMedia([]);
  sourceStore.set({ media: null, sequenceSeconds: 0, lastMedia: null });
}

export async function openProjectAt(path: string): Promise<boolean> {
  try {
    const project = await commands.openProject(path);
    resetViewState();
    leaveHome();
    void rememberProject(path, project);
    return true;
  } catch (e) {
    notify("error", `${i18n.t("file.openFailed")} ${String(e)}`);
    return false;
  }
}

/** « Reprendre ton travail » : rouvre une copie de secours (le projet reste « modifié »). */
export async function openRecovery(key: string): Promise<boolean> {
  try {
    await recoveryApi.restore(key);
    resetViewState();
    leaveHome();
    return true;
  } catch (e) {
    notify("error", `${i18n.t("home.recoveryFailed")} ${String(e)}`);
    return false;
  }
}

export async function openProjectDialog(): Promise<void> {
  if (!(await confirmDiscard())) return;
  const path = await open({
    multiple: false,
    filters: [{ name: i18n.t("file.projectFiles"), extensions: [PROJECT_EXTENSION, "json"] }],
  });
  if (typeof path === "string") await openProjectAt(path);
}

export async function saveProject(saveAs: boolean): Promise<void> {
  try {
    if (!saveAs) {
      const status = await commands.saveProject(null);
      notify("ok", i18n.t("file.saved"));
      remember(status.file);
      return;
    }
  } catch {
    // jamais enregistré : on demande un emplacement
  }
  try {
    // Dans le `try` : un dialogue refusé (permission Tauri manquante) échouait en silence.
    const path = await save({
      filters: [{ name: i18n.t("file.projectFiles"), extensions: [PROJECT_EXTENSION] }],
    });
    if (!path) return;
    const status = await commands.saveProject(path);
    notify("ok", i18n.t("file.saved"));
    remember(status.file);
  } catch (e) {
    notify("error", `${i18n.t("file.saveFailed")} ${String(e)}`);
  }
}

function remember(file: string | null): void {
  const project = projectStore.get().project;
  if (file && project) void rememberProject(file, project);
}

/** « Nouveau projet… » : le dialog des formats (fichiers éventuellement déposés). */
export async function askNewProject(files: string[] = []): Promise<void> {
  if (!(await confirmDiscard())) return;
  newProjectStore.set({ open: true, files });
}

/**
 * Crée le projet. `settings` = `null` : « Automatique », la séquence prendra le format du
 * premier clip (toast « Projet réglé sur… »). Les fichiers déposés sont importés puis posés
 * bout à bout : une étape d'annulation pour l'import, une pour le placement.
 */
export async function createProject(
  settings: NewProjectSettings | null,
  files: string[],
): Promise<void> {
  try {
    await commands.newProject(settings, i18n.t("composition.defaultName"));
  } catch (e) {
    notify("error", `${i18n.t("errors.unknown")} ${String(e)}`);
    return;
  }
  resetViewState();
  leaveHome();
  newProjectStore.set({ open: false, files: [] });
  track("project_created", { with_media: files.length > 0 });
  if (files.length === 0) return;
  const imported = await importPaths(files, { byRecording: true });
  if (imported.length === 0) return;
  const project = await commands.getProject();
  const sequence = activeSequence(project);
  if (!sequence) return;
  let at = sequenceEnd(sequence);
  const list = [];
  for (const media of imported) {
    const asset = project.media.find((m) => m.id === media);
    if (!asset?.info) continue;
    list.push(...placeMediaCommands(project, media, at, "free", newId));
    at += asset.info.kind === "image" ? project.settings.still_image_duration : asset.info.duration;
  }
  await run("history.append", list);
}

/** Écran d'accueil : la fenêtre principale n'a pas de projet à montrer tant qu'il est là. */
export function showHome(): void {
  homeStore.set(true);
}

/** État vide de la timeline (V9) : choisir des fichiers, puis les poser bout à bout dès 0. */
export async function importToTimeline(): Promise<void> {
  const media = await whenMediaReady(await importWithDialog());
  if (media.length === 0) return;
  const placed = placeMediaBatch(await commands.getProject(), media, 0, newId);
  await run("history.place", placed.commands);
}

/**
 * Premier dépôt (ou « Choisir des fichiers ») sur l'accueil : le projet est créé tout de suite,
 * au format du premier média (« Automatique »), sans dialog. Le format se règle ensuite dans
 * les réglages de la composition ; « Nouveau projet » garde son dialog pour un projet vide.
 */
export async function startFromFiles(files: string[]): Promise<void> {
  if (files.length === 0 || !(await confirmDiscard())) return;
  await createProject(null, files);
}
