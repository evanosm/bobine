import { commands } from "../bindings";
import { reportIpcError } from "../lib/ipc";
import { createStore } from "../lib/store";

/**
 * Préécoute du panneau Fichiers (0.3) : le son est décodé et joué par Rust sur une sortie à
 * part (`browser/preview.rs`, tous les formats importables) ; l'UI ne fait que demander et
 * suivre la position pour dessiner la tête de lecture sur la forme d'onde.
 */
export type PreviewState = {
  path: string | null;
  positionMs: number;
  durationMs: number;
};

const IDLE: PreviewState = { path: null, positionMs: 0, durationMs: 0 };

export const previewStore = createStore<PreviewState>(IDLE);

let timer: ReturnType<typeof setInterval> | null = null;
/** Le fichier demandé, avant que Rust n'ait confirmé (évite un clignotement de l'état). */
let pending: string | null = null;

function poll(): void {
  void commands
    .browserPreviewStatus()
    .then((status) => {
      if (pending && status.path !== pending && !status.failed) return;
      pending = null;
      if (!status.path) {
        stopPolling();
        previewStore.set(IDLE);
        return;
      }
      previewStore.set({
        path: status.path,
        positionMs: status.position_ms,
        durationMs: status.duration_ms,
      });
    })
    .catch(reportIpcError);
}

function startPolling(): void {
  if (timer) return;
  timer = setInterval(poll, 50);
}

function stopPolling(): void {
  if (!timer) return;
  clearInterval(timer);
  timer = null;
}

/**
 * Joue `path` à partir de `fromMs`. Rust renvoie le chemin canonique : la ligne jouée se
 * reconnaît par `isPreviewing`, qui compare la fin du chemin.
 */
export function playPreview(path: string, fromMs = 0): void {
  pending = path;
  previewStore.set({ path, positionMs: fromMs, durationMs: previewStore.get().durationMs });
  void commands
    .browserPreviewPlay(path, Math.max(0, Math.round(fromMs)))
    .then(startPolling)
    .catch(() => {
      pending = null;
      previewStore.set(IDLE);
    });
}

export function stopPreview(): void {
  pending = null;
  stopPolling();
  previewStore.set(IDLE);
  void commands.browserPreviewStop().catch(reportIpcError);
}

export function togglePreview(path: string): void {
  if (isPreviewing(previewStore.get(), path)) stopPreview();
  else playPreview(path);
}

/** Le fichier joué est-il `path` (chemin demandé ou canonique renvoyé par Rust) ? */
export function isPreviewing(state: PreviewState, path: string): boolean {
  if (!state.path) return false;
  if (state.path === path) return true;
  const tail = (p: string) => p.split(/[\\/]/).slice(-2).join("/");
  return tail(state.path) === tail(path);
}
