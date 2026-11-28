import { type RefObject, useEffect } from "react";
import { commands } from "../../bindings";
import { layoutStore } from "../../layout/store";
import { reportIpcError } from "../../lib/ipc";
import { themeVersionStore } from "../../styles/theme";
import { cancelViewAnimation, FIT_VIEW, frameRect, viewerViewStore } from "./viewerView";

/**
 * Envoie au backend la position du viewer en pixels physiques, à chaque changement de
 * taille de l'élément, de la fenêtre ou du layout des panneaux (le viewer peut être déplacé
 * sans changer de taille). wgpu dessine la vidéo exactement dans ce rectangle, sous la
 * webview transparente. Quand le panneau disparaît (fermé, onglet masqué), le rectangle
 * envoyé est vide : wgpu ne dessine plus rien.
 */
/**
 * Effacement du rectangle différé d'une frame : quand on change de layout, l'ancien viewer est
 * démonté et le nouveau monté dans la même mise à jour. Le nouveau annule l'effacement, et
 * wgpu ne dessine jamais une frame vide entre les deux (V0 : aucune frame perdue).
 */
let pendingClear = 0;

export function useViewerRect(ref: RefObject<HTMLElement | null>): void {
  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    cancelAnimationFrame(pendingClear);

    let frame = 0;
    let last = "";
    const send = () => {
      // Au plus un envoi par frame d'affichage, même si plusieurs événements arrivent.
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const rect = element.getBoundingClientRect();
        const scale = window.devicePixelRatio;
        const next = {
          x: Math.round(rect.left * scale),
          y: Math.round(rect.top * scale),
          width: Math.round(rect.width * scale),
          height: Math.round(rect.height * scale),
        };
        const key = `${next.x},${next.y},${next.width},${next.height}`;
        if (key === last) return;
        last = key;
        void commands.setViewerRect(next).catch(reportIpcError);
      });
    };

    const observer = new ResizeObserver(send);
    observer.observe(element);
    window.addEventListener("resize", send);
    const stopLayout = layoutStore.subscribe(send);
    send();
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      window.removeEventListener("resize", send);
      stopLayout();
      pendingClear = requestAnimationFrame(() => {
        void commands.setViewerRect({ x: 0, y: 0, width: 0, height: 0 }).catch(reportIpcError);
      });
    };
  }, [ref]);
}

/** Couleur CSS (token, oklch compris) en sRGB 0 à 1, lue en la peignant dans un canvas. */
function cssColorToRgb(color: string): [number, number, number] {
  const canvas = document.createElement("canvas");
  canvas.width = 1;
  canvas.height = 1;
  const context = canvas.getContext("2d");
  if (!context) return [0, 0, 0];
  context.fillStyle = color;
  context.fillRect(0, 0, 1, 1);
  const [r = 0, g = 0, b = 0] = context.getImageData(0, 0, 1, 1).data;
  return [r / 255, g / 255, b / 255];
}

/**
 * Envoie au moteur le cadre de l'image (zoom et déplacement, `viewerView.ts`) en pixels
 * physiques, et la couleur du fond autour (`--color-viewer-surround`), pour que l'image se
 * distingue du panneau. Le moteur dessine la toile sur tout le rectangle du viewer et le cadre au rectangle donné.
 */
export function useViewerView(
  ref: RefObject<HTMLElement | null>,
  canvas: { width: number; height: number } | null,
): void {
  const width = canvas?.width ?? 0;
  const height = canvas?.height ?? 0;
  useEffect(() => {
    const element = ref.current;
    if (!element || width === 0 || height === 0) return;
    // Autre image (séquence, rush du moniteur source) : on repart en « Ajuster ».
    cancelViewAnimation();
    viewerViewStore.set(FIT_VIEW);

    let frame = 0;
    let last = "";
    // Le fond autour de l'image ne change qu'avec le thème : lu une fois, puis au changement de
    // thème, jamais pendant un pan ou un pincement (lecture synchrone d'un canvas).
    const readBackground = () => {
      const token = getComputedStyle(element).getPropertyValue("--color-viewer-surround");
      return cssColorToRgb(token.trim() || "#000");
    };
    let background = readBackground();
    const send = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const view = viewerViewStore.get();
        const dpr = window.devicePixelRatio;
        const box = element.getBoundingClientRect();
        const area = { x: box.left, y: box.top, width: box.width, height: box.height };
        // Toujours le cadre de l'UI, « Ajuster » compris : ses marges (plan de travail, 0.6.2)
        // ne sont connues que d'ici.
        const rect = frameRect(area, { width, height }, view, dpr);
        const physical = {
          x: rect.x * dpr,
          y: rect.y * dpr,
          width: rect.width * dpr,
          height: rect.height * dpr,
        };
        const key = JSON.stringify([physical, background]);
        if (key === last) return;
        last = key;
        void commands.setViewerView({ frame: physical, background }).catch(reportIpcError);
      });
    };

    const observer = new ResizeObserver(send);
    observer.observe(element);
    window.addEventListener("resize", send);
    const stopLayout = layoutStore.subscribe(send);
    const stopView = viewerViewStore.subscribe(send);
    // Le fond autour de l'image change avec le thème.
    const stopTheme = themeVersionStore.subscribe(() => {
      background = readBackground();
      send();
    });
    send();
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      window.removeEventListener("resize", send);
      stopLayout();
      stopView();
      stopTheme();
    };
  }, [ref, width, height]);
}
