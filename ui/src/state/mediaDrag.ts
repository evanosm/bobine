import { createStore } from "../lib/store";

/**
 * Glisser un média du panneau Médias vers la timeline. Fait à la main (événements pointer) :
 * sous Windows, Tauri intercepte le drag & drop HTML5 pour les fichiers.
 * Le panneau Médias écrit ici ; la timeline lit la position et pose les clips au relâchement.
 * Des fichiers déposés depuis l'OS sur la timeline passent aussi par ici, une fois importés.
 */
export type MediaDrag = {
  /** Médias glissés, posés bout à bout dans cet ordre (V5 : plusieurs à la fois). */
  media: string[];
  x: number;
  y: number;
  /** `true` à la frame du relâchement : la timeline pose le clip si le pointeur est sur elle. */
  dropped: boolean;
} | null;

export const mediaDragStore = createStore<MediaDrag>(null);
