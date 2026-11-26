import { type MutableRefObject, type RefObject, useEffect } from "react";
import { RULER_HEIGHT, rowsHeight, zoomAround } from "./geometry";
import type { TimelineLatest } from "./useTimelineGestures";
import { animateView, setView, zoomAtPlayhead, zoomAtX } from "./viewState";

/** Événement de geste de WebKit (pincement du trackpad sous macOS), absent des types du DOM. */
type GestureEvent = Event & { scale: number; clientX: number; clientY: number };

/** Facteur de zoom d'un cran de molette (ou d'un pas de pincement transmis en molette). */
export function wheelZoomFactor(deltaY: number): number {
  return Math.exp(-deltaY * 0.0025);
}

/**
 * Cran d'une molette de souris (en lignes, ou pas entier d'au moins 40 px), par opposition au
 * défilement continu d'un trackpad (petits pas fractionnaires).
 */
export function isWheelNotch(e: Pick<WheelEvent, "deltaMode" | "deltaX" | "deltaY">): boolean {
  if (e.deltaMode !== 0) return true;
  const delta = Math.abs(e.deltaY) >= Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
  return Number.isInteger(delta) && Math.abs(delta) >= 40;
}

/**
 * Abscisse d'ancrage du zoom dans la zone des clips : le pointeur s'il est au-dessus des clips,
 * sinon `null` (on retombe sur la tête de lecture).
 */
export function pointerAnchor(clientX: number, canvasLeft: number, width: number): number | null {
  const x = clientX - canvasLeft;
  return x >= 0 && x <= width ? x : null;
}

/** Vue de la timeline au début d'un glisser au clic molette. */
export type PanStart = { scrollX: number; scrollY: number; pxPerSecond: number };

/**
 * Glisser au clic molette (demande du 2026-11-25) : la timeline suit la main, comme une feuille
 * qu'on tire. `dx` et `dy` en pixels depuis le début du geste ; `maxScrollY` borne le bas.
 */
export function panned(
  start: PanStart,
  dx: number,
  dy: number,
  maxScrollY: number,
): { scrollX: number; scrollY: number } {
  return {
    scrollX: Math.max(0, start.scrollX - dx / start.pxPerSecond),
    scrollY: Math.min(maxScrollY, Math.max(0, start.scrollY - dy)),
  };
}

/**
 * Molette et trackpad sur la timeline (en-têtes ET clips, audit timeline-10). Défilement à deux
 * doigts appliqué tel quel (l'inertie vient du système, pas d'un lissage en JS) ; Maj =
 * horizontal ; Alt + molette = zoom sur la tête de lecture (V0) ; pincement (molette avec Ctrl,
 * ou événements `gesture*` de WebKit) = zoom centré sur le pointeur.
 */
export function useTimelineWheel(
  gridRef: RefObject<HTMLDivElement | null>,
  canvasRef: RefObject<HTMLCanvasElement | null>,
  latest: MutableRefObject<TimelineLatest>,
): void {
  useEffect(() => {
    const grid = gridRef.current;
    if (!grid) return;

    /**
     * Zoom autour du pointeur s'il survole les clips, sinon autour de la tête de lecture.
     * `smooth` : cran de molette (glissé) ; pincement : appliqué tel quel, collé aux doigts.
     */
    const zoomAt = (factor: number, clientX: number, smooth: boolean) => {
      const box = canvasRef.current?.getBoundingClientRect();
      const anchor = box ? pointerAnchor(clientX, box.left, box.width) : null;
      if (anchor == null) zoomAtPlayhead(factor);
      else if (smooth) zoomAtX(factor, anchor);
      else setView((v) => zoomAround(v, factor, anchor));
    };
    // Pincement en cours (WebKit) : la molette avec Ctrl qui l'accompagne parfois est ignorée.
    let gestureScale: number | null = null;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const l = latest.current;
      const notch = isWheelNotch(e);
      // Les crans d'une molette glissent ; le trackpad (inertie du système) reste direct.
      const scroll = notch ? animateView : setView;
      // Ctrl+molette (et pincement, que WebKit envoie avec Ctrl) ou Cmd+molette sous macOS.
      if (e.ctrlKey || e.metaKey) {
        if (gestureScale == null) zoomAt(wheelZoomFactor(e.deltaY), e.clientX, notch);
      } else if (e.altKey) {
        zoomAtPlayhead(wheelZoomFactor(e.deltaY));
      } else if (e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
        const delta = (e.shiftKey ? e.deltaY : e.deltaX) / l.view.pxPerSecond;
        scroll((v) => ({ ...v, scrollX: Math.max(0, v.scrollX + delta) }));
      } else {
        const max = Math.max(0, rowsHeight(l.rows) - (l.size.height - RULER_HEIGHT) + 24);
        scroll((v) => ({ ...v, scrollY: Math.min(max, Math.max(0, v.scrollY + e.deltaY)) }));
      }
    };
    const onGestureStart = (e: Event) => {
      e.preventDefault();
      gestureScale = (e as GestureEvent).scale || 1;
    };
    const onGestureChange = (e: Event) => {
      e.preventDefault();
      const g = e as GestureEvent;
      const previous = gestureScale ?? 1;
      if (g.scale > 0 && previous > 0) zoomAt(g.scale / previous, g.clientX, false);
      gestureScale = g.scale;
    };
    const onGestureEnd = (e: Event) => {
      e.preventDefault();
      gestureScale = null;
    };
    // Clic molette maintenu : on fait glisser la timeline (horizontal et vertical).
    let pan: { start: PanStart; x: number; y: number; pointer: number } | null = null;
    const onPointerDown = (e: PointerEvent) => {
      if (e.button !== 1) return;
      // Sans ça, Windows lance son défilement automatique et Linux colle la sélection.
      e.preventDefault();
      const { view } = latest.current;
      pan = { start: { ...view }, x: e.clientX, y: e.clientY, pointer: e.pointerId };
      grid.setPointerCapture(e.pointerId);
      grid.style.cursor = "grabbing";
    };
    const onPointerMove = (e: PointerEvent) => {
      if (!pan || e.pointerId !== pan.pointer) return;
      const l = latest.current;
      const max = Math.max(0, rowsHeight(l.rows) - (l.size.height - RULER_HEIGHT) + 24);
      const next = panned(pan.start, e.clientX - pan.x, e.clientY - pan.y, max);
      setView((v) => ({ ...v, ...next }));
    };
    const onPointerEnd = (e: PointerEvent) => {
      if (!pan || e.pointerId !== pan.pointer) return;
      pan = null;
      grid.style.cursor = "";
      if (grid.hasPointerCapture(e.pointerId)) grid.releasePointerCapture(e.pointerId);
    };
    const onAuxClick = (e: MouseEvent) => {
      if (e.button === 1) e.preventDefault();
    };
    grid.addEventListener("pointerdown", onPointerDown, true);
    grid.addEventListener("pointermove", onPointerMove);
    grid.addEventListener("pointerup", onPointerEnd);
    grid.addEventListener("pointercancel", onPointerEnd);
    grid.addEventListener("auxclick", onAuxClick);
    grid.addEventListener("wheel", onWheel, { passive: false });
    grid.addEventListener("gesturestart", onGestureStart);
    grid.addEventListener("gesturechange", onGestureChange);
    grid.addEventListener("gestureend", onGestureEnd);
    return () => {
      grid.removeEventListener("pointerdown", onPointerDown, true);
      grid.removeEventListener("pointermove", onPointerMove);
      grid.removeEventListener("pointerup", onPointerEnd);
      grid.removeEventListener("pointercancel", onPointerEnd);
      grid.removeEventListener("auxclick", onAuxClick);
      grid.removeEventListener("wheel", onWheel);
      grid.removeEventListener("gesturestart", onGestureStart);
      grid.removeEventListener("gesturechange", onGestureChange);
      grid.removeEventListener("gestureend", onGestureEnd);
    };
  }, [gridRef, canvasRef, latest]);
}
