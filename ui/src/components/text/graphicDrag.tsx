import { type PointerEvent as ReactPointerEvent, useEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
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

/** Zone du viewer sous le pointeur, ou `null`. */
function viewerAt(x: number, y: number): HTMLElement | null {
  const element = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-viewer-drop]");
  return element ?? null;
}

/** Où tomberait un dépôt à (x, y) dans le viewer : décalage du centre, pixels de séquence. */
function viewerPlace(x: number, y: number): DropPlace | null {
  const element = viewerAt(x, y);
  const sequence = activeSequence(projectStore.get().project);
  if (!element || !sequence) return null;
  const rect = element.getBoundingClientRect();
  const cadre = frameRect(
    { x: 0, y: 0, width: rect.width, height: rect.height },
    sequence,
    viewerViewStore.get(),
    window.devicePixelRatio,
  );
  const scale = sequence.width / cadre.width;
  return {
    seconds: 0,
    position: {
      x: Math.round((x - rect.left - cadre.x - cadre.width / 2) * scale),
      y: Math.round((y - rect.top - cadre.y - cadre.height / 2) * scale),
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

/** Libellé court de ce qu'on porte. */
function labelOf(item: GraphicItem, fallback: string): string {
  if (item.type === "shape") return tk(`shape.kinds.${item.kind}`);
  return item.template ? tk(`text.templates.${item.template}`) : fallback;
}

/**
 * Fantôme qui suit le pointeur, et cadre de dépôt sur le viewer quand on le survole : on voit
 * ce qui est porté et où ça va tomber (la timeline, elle, montre sa propre cible).
 */
export function GraphicDragGhost() {
  const { t } = useTranslation();
  const drag = useStore(graphicDragStore);
  const ghost = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // Suit la main sans retard : transform seulement.
    if (drag && ghost.current)
      ghost.current.style.transform = `translate3d(${drag.x + 14}px, ${drag.y + 14}px, 0)`;
  }, [drag]);
  if (!drag) return null;
  const viewer = viewerAt(drag.x, drag.y);
  const rect = viewer?.getBoundingClientRect();
  return createPortal(
    <>
      {rect && (
        <div
          aria-hidden
          className="fade-in pointer-events-none fixed z-50 rounded-md ring-2 ring-accent ring-inset"
          style={{ left: rect.left, top: rect.top, width: rect.width, height: rect.height }}
        >
          <span
            className="absolute size-3 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-accent bg-accent/30"
            style={{ left: drag.x - rect.left, top: drag.y - rect.top }}
          />
        </div>
      )}
      <div
        ref={ghost}
        aria-hidden
        className="pointer-events-none fixed top-0 left-0 z-50 rounded-md border border-accent bg-surface-raised px-2 py-1 text-sm text-fg opacity-90 shadow-[var(--shadow-float)]"
      >
        {labelOf(drag.item, t("text.add"))}
      </div>
    </>,
    document.body,
  );
}
