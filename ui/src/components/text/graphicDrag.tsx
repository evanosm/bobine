import type { PointerEvent as ReactPointerEvent } from "react";
import { playheadStore } from "../../project/playhead";
import { activeSequence, projectStore } from "../../project/useProject";
import { type GraphicItem, graphicDragStore } from "../../state/graphicDrag";
import { frameRect, viewerViewStore } from "../viewer/viewerView";
import { type DropPlace, placeGraphic } from "./textActions";

/**
 * Glisser un modèle de titre (audit du 2026-11-24, P1-5). La position est
 * publiée dans `graphicDragStore` : la timeline montre la place et la piste visées et pose au
 * relâchement ; le viewer est traité ici (le texte se pose à l'endroit lâché).
 */

/** Zone du viewer sous le pointeur, ou `null` (le tiroir qui la recouvre l'emporte). */
export function viewerAt(x: number, y: number): HTMLElement | null {
  const element = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-viewer-drop]");
  return element ?? null;
}

/** Cadre de l'image dans la zone du viewer, en coordonnées de la fenêtre (`frameRect`). */
export function viewerImageRect(
  element: HTMLElement,
): { left: number; top: number; width: number; height: number } | null {
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return null;
  const rect = element.getBoundingClientRect();
  const cadre = frameRect(
    { x: 0, y: 0, width: rect.width, height: rect.height },
    sequence,
    viewerViewStore.get(),
    window.devicePixelRatio,
  );
  return {
    left: rect.left + cadre.x,
    top: rect.top + cadre.y,
    width: cadre.width,
    height: cadre.height,
  };
}

/** Où tomberait un dépôt à (x, y) dans le viewer : décalage du centre, pixels de séquence. */
function viewerPlace(x: number, y: number): DropPlace | null {
  const element = viewerAt(x, y);
  const sequence = activeSequence(projectStore.get().project);
  const image = element && viewerImageRect(element);
  if (!image || !sequence) return null;
  const scale = sequence.width / image.width;
  return {
    seconds: 0,
    position: {
      x: Math.round((x - image.left - image.width / 2) * scale),
      y: Math.round((y - image.top - image.height / 2) * scale),
    },
  };
}

/** Geste d'une vignette : un clic pose à la tête de lecture, un glissé pose où on lâche. */
export function useGraphicDrag(item: GraphicItem, onClick: () => void, disabled: boolean) {
  return (e: ReactPointerEvent<HTMLElement>) => {
    if (disabled || e.button !== 0) return;
    const start = { x: e.clientX, y: e.clientY };
    let dragging = false;
    const move = (ev: PointerEvent) => {
      if (!dragging && Math.hypot(ev.clientX - start.x, ev.clientY - start.y) < 5) return;
      dragging = true;
      document.body.style.cursor = "copy";
      graphicDragStore.set({ item, x: ev.clientX, y: ev.clientY, dropped: false });
    };
    const end = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", cancel);
      document.body.style.cursor = "";
    };
    const up = (ev: PointerEvent) => {
      end();
      if (!dragging) {
        onClick();
        return;
      }
      // Timeline : la position est lue par `useTimelineDrops` à la frame `dropped`.
      graphicDragStore.set({ item, x: ev.clientX, y: ev.clientY, dropped: true });
      graphicDragStore.set(null);
      const place = viewerPlace(ev.clientX, ev.clientY);
      if (place) placeGraphic(item, { ...place, seconds: playheadStore.get().seconds });
    };
    const cancel = () => {
      end();
      graphicDragStore.set(null);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", cancel);
  };
}
