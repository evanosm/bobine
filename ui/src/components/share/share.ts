import { open } from "@tauri-apps/plugin-dialog";
import {
  type AccountView_Serialize as AccountView,
  type CreatedLink,
  commands,
  events,
  type ShareError_Serialize as ShareError,
} from "../../bindings";
import { beginPluginTask, setPluginTaskProgress } from "../../extensions/pluginTasks";
import i18n, { tk } from "../../i18n";
import { notify } from "../../lib/notifications";
import { createStore } from "../../lib/store";
import { planOf } from "../account/account";
import { formatBytes, SHAREABLE_EXTENSIONS } from "../export/exportStore";

/**
 * Partage d'un export par un lien (docs/compte/partage.md) : l'app envoie le fichier (`share.rs`,
 * tâche de fond annulable), crée un lien aux réglages proposés et le donne à copier. Régler le
 * lien, voir les vues et gérer le stockage se fait sur le site (tableau de bord de genez.app).
 */

/** Qui peut partager : compte connecté et offre payante. */
export type ShareGate = "unconfigured" | "signed_out" | "free" | "ok";

export function shareGate(account: AccountView | null): ShareGate {
  if (!account?.configured) return "unconfigured";
  if (!account.signed_in) return "signed_out";
  return planOf(account) === "free" ? "free" : "ok";
}

/** Expiration proposée d'un nouveau lien (contrat §4) : 30 jours. */
export const LINK_DAYS = 30;

export function defaultExpiry(now: Date = new Date()): string {
  return new Date(now.getTime() + LINK_DAYS * 86_400_000).toISOString();
}

export function isShareError(error: unknown): error is ShareError {
  return typeof error === "object" && error !== null && "code" in error && "detail" in error;
}

/** Phrase d'un échec : quoi et quoi faire. Quota et taille citent les chiffres du serveur. */
export function shareErrorText(error: unknown, language: string = i18n.language): string {
  if (!isShareError(error)) return tk("share.errors.server");
  if (error.code === "quota" && error.used !== null && error.limit !== null) {
    return tk("share.errors.quotaOf", {
      used: formatBytes(error.used, language),
      limit: formatBytes(error.limit, language),
    });
  }
  if (error.code === "too_large" && error.limit !== null) {
    return tk("share.errors.tooLargeOf", { limit: formatBytes(error.limit, language) });
  }
  return tk(`share.errors.${error.code}`);
}

/** Ouvre le tableau de bord du site, sur ce fichier, sinon sur le stockage. */
export function openCloudSite(fileId: string | null = null): void {
  void commands.shareOpenSite(fileId).catch((error) => notify("error", shareErrorText(error)));
}

// --- Envoi et lien -------------------------------------------------------------------------

export type UploadState = {
  task: string;
  fileId: string;
  name: string;
  bytes: number;
  progress: number;
  state: "uploading" | "paused" | "linking" | "ready" | "failed";
  link: CreatedLink | null;
  error: ShareError | null;
};

export const uploadsStore = createStore<Record<string, UploadState>>({});

/** Fenêtre du partage : l'export choisi et sa tâche une fois l'envoi ouvert. */
export type ShareDialogState = {
  path: string;
  task: string | null;
  starting: boolean;
  /** Refus à l'ouverture de l'envoi (offre, quota, taille, connexion). */
  error: ShareError | null;
};

export const shareDialogStore = createStore<ShareDialogState | null>(null);

const finishTask = new Map<string, () => void>();

function patchUpload(task: string, patch: Partial<UploadState>): void {
  uploadsStore.set((all) => {
    const current = all[task];
    return current ? { ...all, [task]: { ...current, ...patch } } : all;
  });
}

function endTask(task: string): void {
  finishTask.get(task)?.();
  finishTask.delete(task);
}

function dialogShows(task: string): boolean {
  return shareDialogStore.get()?.task === task;
}

/** Nom affiché d'un chemin. */
export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/** Fichier en ligne : crée son lien, puis le propose (fenêtre ouverte ou message). */
export async function createLink(task: string): Promise<void> {
  const upload = uploadsStore.get()[task];
  if (!upload) return;
  patchUpload(task, { state: "linking", error: null });
  try {
    const link = await commands.shareCreateLink(upload.fileId, defaultExpiry());
    patchUpload(task, { state: "ready", link });
    if (dialogShows(task)) return;
    notify(
      "ok",
      i18n.t("share.linkReady", { name: upload.name }),
      { label: i18n.t("share.copy"), run: () => void copyLink(link.url) },
      { label: i18n.t("share.show"), run: () => showTask(task) },
    );
  } catch (error) {
    patchUpload(task, { state: "failed", error: isShareError(error) ? error : null });
    if (!dialogShows(task)) notify("error", shareErrorText(error));
  }
}

let listening = false;

function listen(): void {
  if (listening) return;
  listening = true;
  void events.shareUploadEvent.listen(({ payload }) => {
    const { task, update } = payload;
    const upload = uploadsStore.get()[task];
    if (!upload) return;
    switch (update.type) {
      case "progress":
        patchUpload(task, { progress: update.progress ?? 0, state: "uploading" });
        setPluginTaskProgress(`share:${task}`, update.progress, "share");
        break;
      case "done":
        patchUpload(task, { progress: 1 });
        endTask(task);
        void createLink(task);
        break;
      case "failed":
        patchUpload(task, {
          state: update.resumable ? "paused" : "failed",
          error: update.error,
        });
        if (!update.resumable) endTask(task);
        if (dialogShows(task)) break;
        notify(
          "error",
          update.resumable
            ? i18n.t("share.paused", { name: upload.name })
            : shareErrorText(update.error),
          update.resumable
            ? { label: i18n.t("share.resume"), run: () => resumeUpload(task) }
            : undefined,
        );
        break;
      case "cancelled":
        endTask(task);
        uploadsStore.set((all) => {
          const { [task]: _gone, ...rest } = all;
          return rest;
        });
        shareDialogStore.set((d) => (d?.task === task ? null : d));
        break;
    }
  });
}

/** Lance l'envoi de l'export de la fenêtre. */
export async function startUpload(path: string): Promise<void> {
  listen();
  shareDialogStore.set((d) => (d?.path === path ? { ...d, starting: true, error: null } : d));
  try {
    const started = await commands.shareUpload(path);
    const { task } = started;
    uploadsStore.set((all) => ({
      ...all,
      [task]: {
        task,
        fileId: started.file_id,
        name: started.name,
        bytes: started.bytes,
        progress: 0,
        state: "uploading",
        link: null,
        error: null,
      },
    }));
    finishTask.set(
      task,
      beginPluginTask(`share:${task}`, started.name, "share", () => cancelUpload(task)),
    );
    shareDialogStore.set((d) => (d?.path === path ? { ...d, task, starting: false } : d));
  } catch (error) {
    const failure: ShareError = isShareError(error)
      ? error
      : { code: "server", used: null, limit: null, detail: "" };
    shareDialogStore.set((d) => (d?.path === path ? { ...d, starting: false, error: failure } : d));
  }
}

export function resumeUpload(task: string): void {
  patchUpload(task, { state: "uploading", error: null });
  void commands.shareUploadResume(task).catch((error) => notify("error", shareErrorText(error)));
}

export function cancelUpload(task: string): void {
  void commands.shareUploadCancel(task).catch(() => undefined);
}

/** Rouvre la fenêtre d'un envoi (message « Lien prêt · Afficher »). */
function showTask(task: string): void {
  const upload = uploadsStore.get()[task];
  if (upload) shareDialogStore.set({ path: upload.name, task, starting: false, error: null });
}

/** « Partager » d'un export : ouvre la fenêtre (elle explique s'il faut un compte). */
export function shareExport(path: string): void {
  shareDialogStore.set({ path, task: null, error: null, starting: false });
}

/** « Partager un export… » : choisir une vidéo puis ouvrir la fenêtre. */
export async function shareWithDialog(): Promise<void> {
  const picked = await open({
    multiple: false,
    directory: false,
    filters: [{ name: i18n.t("share.videoFiles"), extensions: SHAREABLE_EXTENSIONS }],
  });
  if (typeof picked === "string") shareExport(picked);
}

/** Copie un lien ; le message dit si c'est fait. */
export async function copyLink(url: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(url);
    notify("ok", i18n.t("share.copied"));
    return true;
  } catch {
    notify("error", i18n.t("share.copyFailed"));
    return false;
  }
}
