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

/** Interrogation à chaque image d'écran (la tête de lecture de la bande suit le refresh de l'écran). */
let polling = false;
let frame: number | null = null;
/** Le fichier demandé, avant que Rust n'ait confirmé (évite un clignotement de l'état). */
let pending: string | null = null;

async function poll(): Promise<void> {
  try {
    const status = await commands.browserPreviewStatus();
    if (!pending || status.path === pending || status.failed) {
      pending = null;
      if (!status.path) {
        stopPolling();
        previewStore.set(IDLE);
      } else {
        previewStore.set({
          path: status.path,
          positionMs: status.position_ms,
          durationMs: status.duration_ms,
        });
      }
    }
  } catch (error) {
    reportIpcError(error);
  }
  // Une interrogation à la fois, relancée à l'image d'écran suivante tant que ça joue.
  frame = polling ? requestAnimationFrame(() => void poll()) : null;
}

function startPolling(): void {
  if (polling) return;
  polling = true;
  frame = requestAnimationFrame(() => void poll());
}

function stopPolling(): void {
  polling = false;
  if (frame !== null) cancelAnimationFrame(frame);
  frame = null;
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
