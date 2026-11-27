import { type RefObject, useRef } from "react";
import { useWebviewFrames } from "./webviewFrames";

/**
 * Image du viewer quand le moteur n'a pas de surface (0.5-G, Linux) : un canvas posé au
 * rectangle que le moteur a composé (partie visible du cadre), sous l'overlay et les poignées.
 * Caché jusqu'à la première image. Ne capte aucun clic.
 */
export function WebviewCanvas({ container }: { container: RefObject<HTMLElement | null> }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useWebviewFrames(canvas, container);
  return <canvas ref={canvas} aria-hidden className="pointer-events-none invisible absolute" />;
}
