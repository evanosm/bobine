import { createContext, useContext } from "react";

/**
 * Langage « Scène » de l'Inspector (0.6.1) : sous ce contexte, `NumberField` se dessine en ligne
 * `.prop` (libellé à gauche, valeur en mono à droite, losange au bout), `Section` et `Toggle`
 * suivent. Hors de l'Inspector (export, réglages, dialogs), rien ne change.
 */
export const PropLook = createContext(false);

export function usePropLook(): boolean {
  return useContext(PropLook);
}
