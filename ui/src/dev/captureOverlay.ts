import type { Overlay } from "../components/timeline/draw";
import { createStore } from "../lib/store";

/**
 * Développement seulement : aperçu d'un geste de la timeline posé par une directive de capture
 * (`VITE_CAPTURE_OPEN=transition:drag`), pour le voir à l'écran sans simuler de clic.
 * `TimelinePanel` ne l'écoute qu'en développement.
 */
export const captureOverlayStore = createStore<Overlay | null>(null);
