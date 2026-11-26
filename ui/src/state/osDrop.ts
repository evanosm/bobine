import { IS_MAC } from "../actions/shortcuts";
import { createStore } from "../lib/store";
import { projectStore } from "../project/useProject";

/**
 * Fichiers glissés depuis le Finder ou l'explorateur (événements natifs de Tauri, pas de
 * drag & drop HTML5). Le survol est publié ici pour que la timeline montre où ils tomberont.
 */
export const osDragStore = createStore<{ x: number; y: number } | null>(null);

/**
 * Position d'un événement de dépôt de Tauri en pixels CSS. Tauri la type « physique », mais
 * sous macOS wry la donne en points (déjà en pixels CSS) ; sous Windows et Linux, ce sont de
 * vrais pixels physiques. Diviser partout par le devicePixelRatio visait, sur un écran Retina,
 * un point deux fois trop près du coin de la fenêtre (bug : le dépôt ratait la timeline).
 */
export function osDropPoint(position: { x: number; y: number }): { x: number; y: number } {
  const scale = IS_MAC ? 1 : window.devicePixelRatio || 1;
  return { x: position.x / scale, y: position.y / scale };
}

/**
 * Attend que les médias importés soient dans le projet côté UI, analysés. L'import se termine
 * AVANT que l'événement `project-changed` n'arrive : sans cette attente, la timeline ne
 * trouvait pas encore les nouveaux médias et ne posait rien.
 */
export function whenMediaReady(ids: string[], timeoutMs = 5000): Promise<string[]> {
  const ready = () => {
    const media = projectStore.get().project?.media ?? [];
    return ids.filter((id) => media.some((m) => m.id === id && m.info));
  };
  return new Promise((resolve) => {
    if (ready().length === ids.length) {
      resolve(ids);
      return;
    }
    const timer = setTimeout(() => {
      stop();
      resolve(ready());
    }, timeoutMs);
    const stop = projectStore.subscribe(() => {
      if (ready().length < ids.length) return;
      clearTimeout(timer);
      stop();
      resolve(ids);
    });
  });
}
