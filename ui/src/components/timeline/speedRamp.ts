import { createStore } from "../../lib/store";

/**
 * Courbe de vitesse sur le clip (0.6.4, UX-2, sur le modèle du retime de Resolve) : le graphe de
 * vitesse s'ouvre AU-DESSUS du clip, aligné sur le temps de la timeline (début et fin du graphe
 * = bords du clip), au lieu d'être loin dans l'Inspector. Un seul clip à la fois ; l'état n'est
 * pas dans le projet.
 */
export const speedRampStore = createStore<string | null>(null);

/** Hauteur du graphe et de son en-tête, en pixels. */
export const RAMP_GRAPH_HEIGHT = 96;
export const RAMP_HEAD_HEIGHT = 32;
const GAP = 6;
/** En dessous, le graphe serait illisible : il garde cette largeur et déborde du clip à droite. */
export const RAMP_MIN_WIDTH = 160;

export type RampPlace = { left: number; width: number; top: number; below: boolean };

/**
 * Place du panneau dans la zone des pistes. `x0` / `x1` : bords du clip ; `clipTop` /
 * `clipBottom` : haut et bas de sa piste à l'écran ; `areaTop` : bas de la règle ; `areaHeight` :
 * hauteur de la zone. Au-dessus du clip s'il y a la place, sinon dessous ; jamais plus haut que
 * la règle.
 */
export function rampPlace(
  x0: number,
  x1: number,
  clipTop: number,
  clipBottom: number,
  areaTop: number,
  areaHeight: number,
  total = RAMP_GRAPH_HEIGHT + RAMP_HEAD_HEIGHT,
  minWidth = RAMP_MIN_WIDTH,
): RampPlace {
  const width = Math.max(minWidth, x1 - x0);
  const above = clipTop - GAP - total;
  if (above >= areaTop) return { left: x0, width, top: above, below: false };
  const under = clipBottom + GAP;
  if (under + total <= areaHeight) return { left: x0, width, top: under, below: true };
  // Ni l'un ni l'autre : on garde le haut de la zone (le panneau couvre la piste).
  return { left: x0, width, top: areaTop, below: false };
}
