import type { Clip, ClipEffect, Command_Deserialize } from "../../bindings";
import { createStore } from "../../lib/store";
import type { Space } from "../../project/masks";
import { numberAt, type Point } from "../../project/motion";
import { effectProp } from "../../project/props";

/**
 * Poignées de l'effet « coins » (`corner_pin`, 0.6.4) dans le viewer. Fonctions PURES (testées
 * dans `cornerPin.test.ts`). Les réglages sont le DÉPLACEMENT de chaque coin en pixels de la
 * SOURCE, avant la transformation du clip : on passe par le repère du calque (`layerSpace`,
 * pixels de séquence depuis son centre, sans placement), où un pixel de source vaut `fit`
 * pixels, puis par le placement du clip (échelle, rotation, parents) que `Space` porte.
 */

/** Effets ouverts dans l'Inspector du clip choisi : seuls leurs poignées se montrent. */
export const openEffectsStore = createStore<ReadonlySet<string>>(new Set());

/** Clés des coins : haut-gauche, haut-droite, bas-droite, bas-gauche (ordre de `CORNER_PIN_KEYS`). */
export const CORNER_NAMES = ["tl", "tr", "br", "bl"] as const;

/** Bornes des réglages (`clip_effects.rs`). */
const LIMIT = 16384;

/** Les huit déplacements (x puis y, coin par coin) à l'instant `local` du clip. */
export function cornerOffsets(effect: ClipEffect, local: number): number[] {
  return CORNER_NAMES.flatMap((name) =>
    (["x", "y"] as const).map((axis) => {
      const anim = effect.params[`${name}_${axis}`];
      return anim ? numberAt(anim, local) : 0;
    }),
  );
}

/** Les coins d'une image de `base` (pixels de source) déplacés, dans le repère du calque. */
export function cornerPoints(
  base: { width: number; height: number },
  fit: number,
  offsets: number[],
): Point[] {
  const w = base.width * fit;
  const h = base.height * fit;
  const rest = [
    { x: -w / 2, y: -h / 2 },
    { x: w / 2, y: -h / 2 },
    { x: w / 2, y: h / 2 },
    { x: -w / 2, y: h / 2 },
  ];
  return rest.map((p, i) => ({
    x: p.x + (offsets[2 * i] ?? 0) * fit,
    y: p.y + (offsets[2 * i + 1] ?? 0) * fit,
  }));
}

/** Les coins à l'écran (placement du clip compris). */
export function cornerScreenPoints(
  space: Space,
  base: { width: number; height: number },
  fit: number,
  offsets: number[],
): Point[] {
  return cornerPoints(base, fit, offsets).map((p) => space.toScreen(p));
}

/**
 * Déplacements après avoir amené le coin `index` au point d'écran `screen` : les autres coins ne
 * bougent pas. Arrondis au dixième de pixel de source, bornés.
 */
export function dragCorner(
  space: Space,
  base: { width: number; height: number },
  fit: number,
  offsets: number[],
  index: number,
  screen: Point,
): number[] {
  const at = space.fromScreen(screen);
  const w = base.width * fit;
  const h = base.height * fit;
  const rest = [
    { x: -w / 2, y: -h / 2 },
    { x: w / 2, y: -h / 2 },
    { x: w / 2, y: h / 2 },
    { x: -w / 2, y: h / 2 },
  ][index];
  if (!rest || fit <= 0) return offsets;
  const round = (v: number) => Math.max(-LIMIT, Math.min(LIMIT, Math.round(v * 10) / 10));
  const next = [...offsets];
  next[2 * index] = round((at.x - rest.x) / fit);
  next[2 * index + 1] = round((at.y - rest.y) / fit);
  return next;
}

/**
 * Commandes d'un geste : pour chacun des huit réglages qui change, une keyframe s'il est animé
 * (auto-key), sinon une valeur fixe. Un geste = une transaction.
 */
export function cornerPinCommands(
  clip: Clip,
  effect: ClipEffect,
  local: number,
  start: number[],
  next: number[],
): Command_Deserialize[] {
  const list: Command_Deserialize[] = [];
  CORNER_NAMES.forEach((name, corner) => {
    (["x", "y"] as const).forEach((axis, a) => {
      const i = 2 * corner + a;
      const value = next[i];
      if (value === undefined || value === start[i]) return;
      const key = `${name}_${axis}`;
      const prop = effectProp(effect.id, key);
      list.push(
        effect.params[key]?.type === "keyframed"
          ? { type: "SetKeyframe", clip: clip.id, prop, time: local, value, easing: null }
          : { type: "SetClipProp", clip: clip.id, prop, value },
      );
    });
  });
  return list;
}
