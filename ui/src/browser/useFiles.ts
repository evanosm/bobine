import { createStore } from "../lib/store";
import { importPaths } from "../project/importFiles";
import { openSource } from "../project/source";
import { mediaDragStore } from "../state/mediaDrag";
import { osDragStore, whenMediaReady } from "../state/osDrop";

/**
 * Utiliser un fichier ou un dossier du panneau Fichiers (0.3) : il n'est importé dans le projet
 * qu'à ce moment-là (glisser vers la timeline ou les Médias, double-clic, « Importer dans le
 * projet »). Un fichier déjà importé n'est pas importé une seconde fois (`importPaths`), l'ordre
 * de la sélection est gardé et un fichier refusé (illisible) est simplement absent.
 */
async function mediaFor(paths: readonly string[], announce = false): Promise<string[]> {
  return whenMediaReady(await importPaths([...paths], { announce }));
}

/** Importer sans poser : le bilan (importés, déjà là) s'affiche. */
export async function importIntoProject(paths: readonly string[]): Promise<void> {
  await mediaFor(paths, true);
}

/** Double-clic : le fichier s'ouvre dans le moniteur source (V1). */
export async function openInSourceMonitor(path: string): Promise<void> {
  const [media] = await mediaFor([path]);
  if (media) openSource(media, 0);
}

/** Fichiers glissés depuis le panneau (affichés près du pointeur, portail). */
export type FileDrag = { paths: string[]; x: number; y: number } | null;
export const fileDragStore = createStore<FileDrag>(null);

/**
 * Glisser des fichiers (événements pointer : sous Windows, Tauri intercepte le glisser-déposer
 * HTML5). La timeline montre où ils tomberont (comme des fichiers venus de l'OS) ; au
 * relâchement sur la timeline, ils sont importés puis posés (`placeMediaBatch`, non destructif),
 * sur le panneau Médias seulement importés.
 */
export function startFileDrag(
  paths: string[],
  start: { x: number; y: number },
  onClick?: () => void,
): void {
  let dragging = false;
  const move = (ev: PointerEvent) => {
    if (!dragging && Math.hypot(ev.clientX - start.x, ev.clientY - start.y) < 5) return;
    dragging = true;
    document.body.style.cursor = "copy";
    fileDragStore.set({ paths, x: ev.clientX, y: ev.clientY });

    osDragStore.set({ x: ev.clientX, y: ev.clientY });
  };
  const stop = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    window.removeEventListener("pointercancel", stop);
    window.removeEventListener("keydown", onKey, true);
    document.body.style.cursor = "";
    fileDragStore.set(null);
    osDragStore.set(null);
  };
  const up = (ev: PointerEvent) => {
    stop();
    if (!dragging) onClick?.();
    else void dropFiles(paths, ev.clientX, ev.clientY);
  };
  const onKey = (ev: KeyboardEvent) => {
    if (ev.key !== "Escape" || !dragging) return;
    ev.preventDefault();
    ev.stopPropagation();
    stop();
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
  window.addEventListener("pointercancel", stop);
  window.addEventListener("keydown", onKey, true);
}

async function dropFiles(paths: string[], x: number, y: number): Promise<void> {
  const target = document.elementFromPoint(x, y);
  if (target?.closest("[data-timeline-drop]")) {
    const media = await mediaFor(paths);
    if (media.length === 0) return;
    mediaDragStore.set({ media, x, y, dropped: true });
    mediaDragStore.set(null);
    return;
  }
  if (target?.closest("[data-media-drop]")) await importIntoProject(paths);
}
