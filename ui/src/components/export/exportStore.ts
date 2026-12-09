import { IS_MAC } from "../../actions/shortcuts";
import { commands, type ExportStatus, type ExportTask, events } from "../../bindings";
import i18n from "../../i18n";
import { tellWhenAway } from "../../lib/attention";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { createStore } from "../../lib/store";

/**
 * File d'export (0.3.3) : la file vit côté Rust (`export_queue.rs`), l'UI en affiche la dernière
 * liste reçue. Elle survit donc à un changement d'écran. Chaque tâche est figée à l'ajout.
 */
export const exportQueueStore = createStore<ExportTask[]>([]);

/** État de la tâche qui encode, ou de celle qui vient de finir ; null sinon. */
export const exportStatusStore = createStore<ExportStatus | null>(null);

export type QueueSummary = {
  /** Tâche qui encode. */
  running: ExportTask | null;
  /** Avancement de la tâche en cours, entre 0 et 1. */
  progress: number;
  waiting: number;
};

export function isExporting(
  status: ExportStatus | null,
): status is Extract<ExportStatus, { state: "preparing" | "measuring" | "encoding" }> {
  return (
    status?.state === "preparing" || status?.state === "measuring" || status?.state === "encoding"
  );
}

/** Ce que montre l'indicateur de la barre du haut : tâche en cours, avancement, nombre en attente. */
export function queueSummary(tasks: ExportTask[]): QueueSummary {
  const running = tasks.find((t) => isExporting(t.status)) ?? null;
  const status = running?.status;
  const progress =
    status && isExporting(status) ? Math.min(1, Math.max(0, status.progress ?? 0)) : 0;
  return { running, progress, waiting: tasks.filter((t) => t.status.state === "waiting").length };
}

/** Tâches qui viennent de se terminer entre deux listes (pour les notices). */
export function justFinished(before: ExportTask[], after: ExportTask[]): ExportTask[] {
  return after.filter((task) => {
    const finished = ["done", "failed", "cancelled"].includes(task.status.state);
    const previous = before.find((t) => t.id === task.id);
    return finished && previous !== undefined && previous.status.state !== task.status.state;
  });
}

/** Annule la tâche (en cours : la suivante démarre ; en attente : elle est sautée). */
export function cancelExportTask(id: string): void {
  void commands.cancelExport(id).catch(reportIpcError);
}

export function removeExportTask(id: string): void {
  void commands.removeExport(id).catch(reportIpcError);
}

/** Vidéos qu'on peut partager par un lien (un export audio seul ne l'est pas). */
export const SHAREABLE_EXTENSIONS = ["mp4", "mov", "m4v", "webm", "mkv"];

export function isShareable(path: string): boolean {
  const ext = path.split(".").pop()?.toLowerCase() ?? "";
  return SHAREABLE_EXTENSIONS.includes(ext);
}

/**
 * « Partager » d'un export terminé (notice, file d'export). Import différé : `share.ts` lit
 * `formatBytes` ici, pas de cycle au chargement.
 */
export async function shareExportLater(path: string): Promise<void> {
  const { shareExport } = await import("../share/share");
  shareExport(path);
}

/** Tâches lancées par « Exporter et partager » : l'envoi part seul à la fin du rendu. */
const shareAfter = new Set<string>();

export function shareWhenDone(taskId: string): void {
  shareAfter.add(taskId);
}

export function revealExported(path: string): void {
  void commands.revealExport(path).catch(() => notify("error", i18n.t("export.missing")));
}

/**
 * Moment de plaisir n° 1 (V0) : la bobine tourne puis une coche, au PREMIER export réussi de
 * la session seulement, désactivable (`celebrationEnabled`, réglage par utilisateur).
 */
export const celebrationStore = createStore<string | null>(null);
const CELEBRATION_KEY = "bobine.export.celebration";

function readCelebrationSetting(): boolean {
  try {
    return localStorage.getItem(CELEBRATION_KEY) !== "off";
  } catch {
    return true;
  }
}

export const celebrationEnabled = createStore(readCelebrationSetting());

export function setCelebrationEnabled(enabled: boolean): void {
  celebrationEnabled.set(enabled);
  try {
    localStorage.setItem(CELEBRATION_KEY, enabled ? "on" : "off");
  } catch {
    // stockage indisponible : le réglage vaut pour la session
  }
}

let celebrated = false;

/** Vrai une seule fois par session, et seulement si le réglage est actif (testé). */
export function shouldCelebrate(enabled: boolean): boolean {
  if (celebrated || !enabled) return false;
  celebrated = true;
  return true;
}

function applyQueue(tasks: ExportTask[]): void {
  const before = exportQueueStore.get();
  exportQueueStore.set(tasks);
  const { running } = queueSummary(tasks);
  const finished = justFinished(before, tasks);
  for (const task of finished) {
    const status = task.status;
    const share = shareAfter.delete(task.id);
    if (status.state === "done") {
      const name = status.path.split(/[\\/]/).pop() ?? status.path;
      const path = status.path;
      if (share && isShareable(path)) {
        void shareExportLater(path);
        void tellWhenAway(i18n.t("attention.exported"), name);
        continue;
      }
      notify(
        "ok",
        i18n.t("export.done", { name, seconds: Math.round(status.seconds ?? 0) }),
        {
          label: i18n.t(IS_MAC ? "export.revealMac" : "export.reveal"),
          run: () => revealExported(path),
        },
        isShareable(path)
          ? { label: i18n.t("share.share"), run: () => void shareExportLater(path) }
          : undefined,
      );
      void tellWhenAway(i18n.t("attention.exported"), name);
      if (shouldCelebrate(celebrationEnabled.get())) celebrationStore.set(name);
    } else if (status.state === "failed") {
      notify("error", `${i18n.t("export.failed")} ${status.message}`);
    }
  }
  const last = finished[finished.length - 1];
  if (running) exportStatusStore.set(running.status);
  else if (last) exportStatusStore.set(last.status);
  else if (isExporting(exportStatusStore.get())) exportStatusStore.set(null);
}

let started = false;

/** Suit la file d'export (à appeler une fois au lancement). */
export function startExportSync(): void {
  if (started) return;
  started = true;
  void commands
    .getExportQueue()
    .then((tasks) => {
      exportQueueStore.set(tasks);
      const { running } = queueSummary(tasks);
      if (running) exportStatusStore.set(running.status);
    })
    .catch(reportIpcError);
  void events.exportQueueChanged.listen((event) => applyQueue(event.payload.tasks));
}

/** « 62,9 Mo », « 1,2 Go » (format localisé). */
export function formatBytes(bytes: number, language: string): string {
  const units = language.startsWith("fr") ? ["o", "Ko", "Mo", "Go"] : ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  const digits = value < 10 && unit > 0 ? 1 : 0;
  return `${new Intl.NumberFormat(language, { maximumFractionDigits: digits }).format(value)} ${units[unit]}`;
}

/** « 1 min 12 s », « 45 s ». */
export function formatDuration(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  const minutes = Math.floor(s / 60);
  return minutes > 0 ? `${minutes} min ${String(s % 60).padStart(2, "0")} s` : `${s} s`;
}

/** Une tâche tourne ou attend. */
export function hasPending(tasks: ExportTask[]): boolean {
  return tasks.some((t) => t.status.state === "waiting" || isExporting(t.status));
}
