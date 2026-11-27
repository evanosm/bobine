import type { Clip, Command_Deserialize, Vec2 } from "../../bindings";
import { MAX_ZOOM, MIN_ZOOM } from "../../project/camera";
import type { Point } from "../../project/motion";
import { type ParentFrame, turn, turnBack } from "../../project/parenting";

/**
 * Gestes sur le cadre d'une caméra dans le viewer (0.6-C). Le viewer montre déjà l'image VUE par
 * la caméra : on « attrape l'image » plutôt que le cadre. Glisser déplace l'image avec la main
 * (le point regardé part dans l'autre sens), tirer un coin vers l'extérieur rapproche, tourner
 * la poignée fait tourner l'image avec la main (le roulis part dans l'autre sens). Fonctions
 * pures, testées dans `cameraGesture.test.ts`.
 */

/** Valeurs PROPRES du clip caméra (avant ses parents) au début du geste. */
export type CameraValues = { position: Point; zoom: number; rotation: number };

/**
 * Point regardé après un glissé de `delta` (pixels de séquence à l'écran). La caméra vue :
 * `écran = zoom · R(-roulis) · (monde - point)` ; pour qu'un point du monde suive la main, le
 * point regardé bouge de `-R(roulis) · delta / zoom`, ramené dans le repère des parents.
 */
export function panned(
  start: CameraValues,
  view: { zoom: number; rotation: number },
  parents: ParentFrame,
  delta: Point,
): Point {
  const world = turn(
    { offset: { x: 0, y: 0 }, scale: -1 / view.zoom, rotation: view.rotation },
    delta,
  );
  const own = turnBack(parents, world);
  return { x: Math.round(start.position.x + own.x), y: Math.round(start.position.y + own.y) };
}

/** Zoom après avoir tiré un coin : rapport des distances au centre du cadre, borné. */
export function zoomed(start: number, center: Point, from: Point, to: Point): number {
  const before = Math.hypot(from.x - center.x, from.y - center.y);
  const after = Math.hypot(to.x - center.x, to.y - center.y);
  if (before < 1) return start;
  const zoom = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, (start * after) / before));
  return Number(zoom.toFixed(4));
}

/** Roulis après avoir tourné la poignée de `turned` degrés : l'image suit la main. */
export function rolled(start: number, turned: number, snap: boolean): number {
  let rotation = start - turned;
  if (snap) rotation = Math.round(rotation / 15) * 15;
  return Number(rotation.toFixed(1));
}

/** Commandes d'un geste : une valeur fixe, ou une keyframe si la propriété est animée (auto-key). */
export function cameraCommands(
  clip: Clip,
  local: number,
  start: CameraValues,
  next: CameraValues,
): Command_Deserialize[] {
  const t = clip.props.transform;
  const set = (
    prop: "position" | "scale" | "rotation",
    animated: boolean,
    value: number | Vec2,
  ): Command_Deserialize =>
    animated
      ? { type: "SetKeyframe", clip: clip.id, prop, time: local, value, easing: null }
      : { type: "SetClipProp", clip: clip.id, prop, value };
  const list: Command_Deserialize[] = [];
  if (next.position.x !== start.position.x || next.position.y !== start.position.y)
    list.push(set("position", t.position.type === "keyframed", next.position));
  if (next.zoom !== start.zoom) list.push(set("scale", t.scale.type === "keyframed", next.zoom));
  if (next.rotation !== start.rotation)
    list.push(set("rotation", t.rotation.type === "keyframed", next.rotation));
  return list;
}
