import type { Clip, PropPath } from "../../bindings";
import { createStore } from "../../lib/store";
import { animatedProps } from "../../project/animation";
import { sameProp } from "../../project/props";

/**
 * Courbe d'une propriété sur la timeline (0.6.4, UX-4) : depuis le nom d'une ligne de keyframes
 * (`Maj+U`), le graphe de valeur ou de vitesse de CETTE propriété s'ouvre contre la ligne,
 * étalé sur tout le clip à l'échelle de la timeline (comme la courbe dans la piste de Resolve,
 * sur le modèle du graphe d'After Effects). Un seul à la fois ; rien dans le projet.
 */
export type LaneCurve = { clip: string; prop: PropPath; mode: "value" | "speed" };
export const laneCurveStore = createStore<LaneCurve | null>(null);

export const LANE_GRAPH_HEIGHT = 140;
export const LANE_HEAD_HEIGHT = 32;
/** Barre « Lisser » du graphe de vitesse, sous le tracé. */
export const LANE_SPEED_FOOTER = 36;
/** Marge horizontale des graphes (`PAD.left` / `PAD.right`) : le tracé tombe sur les bords du clip. */
export const GRAPH_PAD_X = 8;

/**
 * Clip dont la ligne montre la courbe : un clip choisi de la piste qui anime la propriété,
 * sinon le premier de la piste qui l'anime.
 */
export function laneClip(clips: Clip[], prop: PropPath, selected: string[]): Clip | null {
  const animating = clips.filter((c) => animatedProps(c).some((p) => sameProp(p, prop)));
  return animating.find((c) => selected.includes(c.id)) ?? animating[0] ?? null;
}

/** Ouvre la courbe de la ligne, ou la referme si c'est déjà la sienne. */
export function toggleLaneCurve(clip: string, prop: PropPath): void {
  const open = laneCurveStore.get();
  if (open && open.clip === clip && sameProp(open.prop, prop)) {
    laneCurveStore.set(null);
    return;
  }
  laneCurveStore.set({ clip, prop, mode: open?.mode ?? "value" });
}
