import { open } from "@tauri-apps/plugin-dialog";
import {
  type AccountView_Serialize as AccountView,
  type CreatedLink,
  commands,
  events,
  type ShareError_Serialize as ShareError,
  type ShareUploadEvent_Serialize as ShareUploadEvent,
  type ShareWebState,
} from "../../bindings";
import { beginPluginTask, setPluginTaskProgress } from "../../extensions/pluginTasks";
import i18n, { tk } from "../../i18n";
import { notify } from "../../lib/notifications";
import { createStore } from "../../lib/store";
import { planOf } from "../account/account";
import { formatBytes, isShareable, SHAREABLE_EXTENSIONS } from "../export/exportStore";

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

// --- Envoi, lien et version web ------------------------------------------------------------

export type UploadState = {
  task: string;
  /** Fichier ouvert côté serveur ; `null` pendant la préparation de la version web. */
  fileId: string | null;
  name: string;
  bytes: number;
  progress: number;
  /** Temps restant de l'envoi, en secondes, quand le débit est connu. */
  etaS: number | null;
  /** Préparation de la version web sur la machine, puis envoi : en cours, en pause, fini (`sent`) ou abandonné. */
  state: "preparing" | "uploading" | "paused" | "sent" | "failed";
  /** Lien créé dès l'ouverture de l'envoi (§8), copiable pendant qu'il part. */
  link: CreatedLink | null;
  /** Lien refusé : le fichier continue de partir, seul le lien est à redemander. */
  linkError: ShareError | null;
  /** Version web, suivie par `GET /share/files/:id` une fois l'envoi fini. */
  web: ShareWebState;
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
  /** Ouverte AVANT un rendu à partager pour dire un refus : rien à envoyer. */
  before?: boolean;
};

export const shareDialogStore = createStore<ShareDialogState | null>(null);

/** Ligne d'état de la fenêtre : l'envoi, puis la version web. */
export type ShareStatus =
  | { kind: "converting" | "uploading" | "paused"; percent: number }
  | { kind: "preparing" | "ready" | "failed" };

export function shareStatus(upload: UploadState): ShareStatus {
  const percent = Math.round(Math.min(1, Math.max(0, upload.progress)) * 100);
  if (upload.state === "paused") return { kind: "paused", percent };
  // Version web fabriquée sur la machine (§9), avant l'envoi.
  if (upload.state === "preparing") return { kind: "converting", percent };
  if (upload.state !== "sent") return { kind: "uploading", percent };
  if (upload.web === "ready") return { kind: "ready" };
  if (upload.web === "failed") return { kind: "failed" };
  return { kind: "preparing" };
}

/** Attente avant chaque question au serveur sur la version web : vite au début, puis 10 s. */
export function webPollDelay(attempt: number): number {
  return [2_000, 3_000, 5_000, 8_000][attempt] ?? 10_000;
}

/** Au-delà, on cesse de demander (la version web d'un long export prend quelques minutes). */
export const WEB_FOLLOW_FOR_MS = 60 * 60_000;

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

function asShareError(error: unknown): ShareError {
  return isShareError(error) ? error : { code: "server", used: null, limit: null, detail: "" };
}

/** Crée le lien d'un fichier dont l'envoi est ouvert (ou fini) : aucun message, la fenêtre le montre. */
export async function createLink(task: string): Promise<void> {
  const upload = uploadsStore.get()[task];
  if (!upload?.fileId || upload.link) return;
  patchUpload(task, { linkError: null });
  try {
    const link = await commands.shareCreateLink(upload.fileId, defaultExpiry());
    patchUpload(task, { link });
  } catch (error) {
    patchUpload(task, { linkError: asShareError(error) });
    if (!dialogShows(task)) notify("error", shareErrorText(error));
  }
}

/** Erreur passagère : on redemande plus tard au lieu d'abandonner le suivi. */
function passing(error: unknown): boolean {
  return isShareError(error) && ["network", "unavailable", "server"].includes(error.code);
}

/** Version web connue : « Lien prêt » attend `ready` (fenêtre fermée seulement). */
function setWeb(task: string, web: ShareWebState): void {
  const before = uploadsStore.get()[task];
  if (!before || before.web === web) return;
  patchUpload(task, { web });
  if (dialogShows(task)) return;
  const { name, link } = before;
  if (web === "ready" && link) {
    notify(
      "ok",
      i18n.t("share.linkReady", { name }),
      {
        label: i18n.t("share.copy"),
        run: () =>
          void copyLink(link.url).then((ok) => ok && notify("ok", i18n.t("share.copiedNotice"))),
      },
      { label: i18n.t("share.show"), run: () => showTask(task) },
    );
  } else if (web === "failed") {
    notify("error", i18n.t("share.web.failedOf", { name }), {
      label: i18n.t("share.show"),
      run: () => showTask(task),
    });
  }
}

/** Suit la version web jusqu'à `ready` ou `failed` (sondage sans mouvement à l'écran). */
export function followWeb(task: string, attempt = 0, since = Date.now()): void {
  const upload = uploadsStore.get()[task];
  if (!upload?.fileId || upload.web === "ready" || upload.web === "failed") return;
  const { fileId } = upload;
  if (Date.now() - since > WEB_FOLLOW_FOR_MS) return;
  setTimeout(() => {
    commands.shareWebState(fileId).then(
      (web) => {
        setWeb(task, web);
        followWeb(task, attempt + 1, since);
      },
      (error) => {
        // Fichier effacé, compte déconnecté : on cesse de demander, la ligne garde son état.
        if (passing(error)) followWeb(task, attempt + 1, since);
      },
    );
  }, webPollDelay(attempt));
}

/**
 * Nouvelles arrivées avant que `shareUpload` ait rendu sa tâche (le thread part avant la réponse) :
 * gardées puis rejouées, sinon l'ouverture du fichier (et donc le lien) se perdrait.
 */
const early = new Map<string, ShareUploadEvent["update"][]>();

function onUpdate(task: string, update: ShareUploadEvent["update"]): void {
  const upload = uploadsStore.get()[task];
  if (!upload) {
    early.set(task, [...(early.get(task) ?? []), update]);
    return;
  }
  switch (update.type) {
    case "preparing":
      patchUpload(task, { progress: update.progress ?? 0, state: "preparing" });
      setPluginTaskProgress(`share:${task}`, update.progress, "share");
      break;
    case "opened":
      patchUpload(task, {
        fileId: update.file_id,
        bytes: update.bytes,
        progress: 0,
        state: "uploading",
      });
      // Lien dès l'ouverture du fichier (§8), copiable pendant l'envoi.
      void createLink(task);
      break;
    case "progress":
      patchUpload(task, {
        progress: update.progress ?? 0,
        etaS: update.eta_s,
        state: "uploading",
      });
      setPluginTaskProgress(`share:${task}`, update.progress, "share");
      break;
    case "done":
      patchUpload(task, { progress: 1, etaS: null, state: "sent", web: "pending" });
      endTask(task);
      // Lien refusé pendant l'envoi : on le redemande maintenant que le fichier est en ligne.
      if (!upload.link) void createLink(task);
      followWeb(task);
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
}

let listening = false;

function listen(): void {
  if (listening) return;
  listening = true;
  void events.shareUploadEvent.listen(({ payload }) => onUpdate(payload.task, payload.update));
}

/**
 * Lance le partage de l'export de la fenêtre : préparation de la version web si besoin, puis
 * ouverture du fichier (le lien est créé à ce moment, §8), puis envoi.
 */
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
        fileId: null,
        name: started.name,
        bytes: started.bytes,
        progress: 0,
        etaS: null,
        state: "preparing",
        link: null,
        linkError: null,
        web: "uploading",
        error: null,
      },
    }));
    finishTask.set(
      task,
      beginPluginTask(`share:${task}`, started.name, "share", () => cancelUpload(task)),
    );
    shareDialogStore.set((d) => (d?.path === path ? { ...d, task, starting: false } : d));
    const waiting = early.get(task) ?? [];
    early.delete(task);
    for (const update of waiting) onUpdate(task, update);
  } catch (error) {
    const failure = asShareError(error);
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

/** Copie un lien. Le bouton de la fenêtre dit « Copié » ; seul l'échec a un message. */
export async function copyLink(url: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(url);
    return true;
  } catch {
    notify("error", i18n.t("share.copyFailed"));
    return false;
  }
}

// --- Exporter et partager ------------------------------------------------------------------

/** Refus sûrs : le serveur dirait non à l'envoi, inutile de lancer le rendu. */
const REFUSED_FOR_SURE: ShareError["code"][] = [
  "not_configured",
  "signed_out",
  "plan",
  "too_large",
  "quota",
  "links_limit",
  "consent_required",
];

/**
 * Avant un rendu à partager (§8) : compte, offre, taille estimée, stockage et liens. Un refus
 * ouvre la fenêtre de partage qui dit quoi faire, et le rendu ne part pas. Sans réseau, le rendu
 * part quand même : l'envoi dira ce qui bloque.
 */
export async function checkBeforeRender(
  account: AccountView | null,
  estimatedBytes: number | null,
): Promise<boolean> {
  const before = { path: "", task: null, starting: false, before: true };
  if (shareGate(account) !== "ok") {
    shareDialogStore.set({ ...before, error: null });
    return false;
  }
  try {
    await commands.sharePreflight(Math.max(0, Math.round(estimatedBytes ?? 0)));
    return true;
  } catch (error) {
    if (!isShareError(error) || !REFUSED_FOR_SURE.includes(error.code)) return true;
    shareDialogStore.set({ ...before, error });
    return false;
  }
}

/**
 * « Exporter et partager » se montre pour un export vidéo dans un conteneur partageable, dès que
 * cette version a des comptes : sans connexion ou au Gratuit, le bouton dit quoi faire avant le
 * rendu au lieu de disparaître.
 */
export function canExportAndShare(
  account: AccountView | null,
  container: string,
  hasVideo: boolean,
): boolean {
  return hasVideo && shareGate(account) !== "unconfigured" && isShareable(`export.${container}`);
}
