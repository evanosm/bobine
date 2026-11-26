import { type RefObject, useEffect, useRef } from "react";
import { panViewer, registerViewerSurface, zoomViewerAt } from "./viewerView";

/**
 * Gestes de zoom et de déplacement de l'image du viewer, comme dans les autres logiciels :
 * - pincement du trackpad ou Ctrl/Cmd + molette : zoom autour du pointeur ;
 * - défilement (deux doigts, molette) : déplace l'image ;
 * - clic central maintenu : déplace l'image (main).
 * Le clic gauche reste aux poignées de l'overlay (déplacer, redimensionner un calque).
 */
export function useViewerGestures(
  ref: RefObject<HTMLElement | null>,
  canvas: { width: number; height: number } | null,
): void {
  const canvasRef = useRef(canvas);
  canvasRef.current = canvas;

  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    const stop = registerViewerSurface({
      area: () => {
        const box = element.getBoundingClientRect();
        return box.width > 0
          ? { x: box.left, y: box.top, width: box.width, height: box.height }
          : null;
      },
      canvas: () => canvasRef.current,
    });

    const onWheel = (e: WheelEvent) => {
      if (!canvasRef.current) return;
      // `preventDefault` exige un écouteur non passif (sinon la page défilerait aussi).
      e.preventDefault();
      // Molette en lignes (souris classique) : environ 16 px par ligne.
      const unit = e.deltaMode === 1 ? 16 : 1;
      if (e.ctrlKey || e.metaKey) {
        // Le pincement arrive en `ctrlKey` + petits deltas ; borné pour une molette brusque.
        const delta = Math.max(-50, Math.min(50, e.deltaY * unit));
        zoomViewerAt(Math.exp(-delta * 0.01), { x: e.clientX, y: e.clientY });
      } else {
        panViewer(-e.deltaX * unit, -e.deltaY * unit);
      }
    };

    let drag: { id: number; x: number; y: number } | null = null;
    const onPointerDown = (e: PointerEvent) => {
      if (e.button !== 1 || !canvasRef.current) return;
      // Capture : l'overlay (poignées) ne reçoit pas ce geste.
      e.preventDefault();
      e.stopPropagation();
      element.setPointerCapture(e.pointerId);
      drag = { id: e.pointerId, x: e.clientX, y: e.clientY };
      element.style.cursor = "grabbing";
    };
    const onPointerMove = (e: PointerEvent) => {
      if (!drag || e.pointerId !== drag.id) return;
      panViewer(e.clientX - drag.x, e.clientY - drag.y);
      drag = { ...drag, x: e.clientX, y: e.clientY };
    };
    const onPointerUp = (e: PointerEvent) => {
      if (!drag || e.pointerId !== drag.id) return;
      drag = null;
      element.style.cursor = "";
    };
    // Sous Windows, le clic central déclenche le défilement automatique du navigateur.
    const onMouseDown = (e: MouseEvent) => {
      if (e.button === 1) e.preventDefault();
    };

    element.addEventListener("wheel", onWheel, { passive: false });
    element.addEventListener("pointerdown", onPointerDown, { capture: true });
    element.addEventListener("pointermove", onPointerMove);
    element.addEventListener("pointerup", onPointerUp);
    element.addEventListener("pointercancel", onPointerUp);
    element.addEventListener("mousedown", onMouseDown);
    return () => {
      stop();
      element.removeEventListener("wheel", onWheel);
      element.removeEventListener("pointerdown", onPointerDown, { capture: true });
      element.removeEventListener("pointermove", onPointerMove);
      element.removeEventListener("pointerup", onPointerUp);
      element.removeEventListener("pointercancel", onPointerUp);
      element.removeEventListener("mousedown", onMouseDown);
    };
  }, [ref]);
}
