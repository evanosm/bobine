import type {
  BezierPath_Serialize,
  Clip,
  Command_Deserialize,
  Mask,
  MaskMode,
  MediaAsset,
  Sequence,
} from "../bindings";
import { newId } from "../lib/store";
import { mediaOf } from "./clipSource";
import type { Point } from "./motion";
import { type EvaluatedPath, geometryPath, pathAt, shapeBounds, toBezierPath } from "./shapes";

export { toBezierPath };

/**
 * Masques (0.6) côté UI : formes rapides, commandes, tracé évalué. Repère des masques (celui de
 * `crates/core/src/masks.rs`) : pixels de séquence à l'échelle 1, origine au centre du calque
 * (image ajustée au cadre pour un média, le cadre pour un calque d'effets). Rust fait foi ; les
 * commandes sont réservées à l'app (Bob ne les voit pas).
 */

export const MASK_MODES: MaskMode[] = ["add", "subtract", "intersect"];
/** `MAX_MASKS_PER_CLIP` de `masks.rs`. */
export const MAX_MASKS = 16;

export type QuickMask = "rectangle" | "ellipse";

/** Sources qui acceptent des masques (`masks::source_takes_masks`). */
export function takesMasks(clip: Clip): boolean {
  const type = clip.source.type;
  return type === "media" || type === "text" || type === "shape" || type === "adjustment";
}

/** Rectangle ou ellipse aux 3/5 de la taille du calque, centré. */
export function quickMaskPath(kind: QuickMask, base: { width: number; height: number }) {
  const size = { x: Math.round(base.width * 0.6), y: Math.round(base.height * 0.6) };
  const value = { type: "static" as const, value: size };
  return toBezierPath(
    geometryPath(
      kind === "rectangle"
        ? { kind, size: value, corner_radius: { type: "static", value: 0 } }
        : { kind, size: value },
      0,
    ),
  );
}

export function addMaskCommand(
  clip: string,
  path: BezierPath_Serialize,
  id: string = newId(),
): Command_Deserialize {
  return { type: "AddMask", clip, mask: id, path, mode: null };
}

/** Tracé d'un masque à `local` (flicks relatifs au clip), interpolé comme au rendu. */
export function maskPathAt(mask: Mask, local: number): EvaluatedPath {
  return pathAt(mask.path, local);
}

/** Nouveau tracé : une keyframe à `local` si le tracé est animé, sinon la valeur fixe. */
export function setMaskPathCommand(
  clip: string,
  mask: Mask,
  path: EvaluatedPath,
  local: number,
): Command_Deserialize {
  return {
    type: "SetMaskPath",
    clip,
    mask: mask.id,
    path: toBezierPath(path),
    time: mask.path.type === "keyframed" ? local : null,
    easing: null,
  };
}

/** Points d'un rectangle orienté à l'écran ↔ repère d'un calque (voir `layerSpace`). */
export type Space = { toScreen: (p: Point) => Point; fromScreen: (p: Point) => Point };

/** Repère du cadre : un calque d'effets, ou une forme qu'on dessine (pixels de séquence). */
export function frameSpace(
  cadre: { x: number; y: number; width: number; height: number },
  toScreen: number,
): Space {
  const cx = cadre.x + cadre.width / 2;
  const cy = cadre.y + cadre.height / 2;
  return {
    toScreen: (p) => ({ x: cx + p.x * toScreen, y: cy + p.y * toScreen }),
    fromScreen: (p) => ({ x: (p.x - cx) / toScreen, y: (p.y - cy) / toScreen }),
  };
}

/**
 * Taille d'un calque dans le repère de ses masques (pixels de séquence à l'échelle 1) : le cadre
 * pour un calque d'effets, l'image ajustée au cadre pour un média, le dessin pour un texte ou
 * une forme (comme `GraphicLayers::prepare_masks`). `null` si on ne la connaît pas encore.
 */
export function maskBase(
  clip: Clip,
  sequence: Pick<Sequence, "width" | "height">,
  media: MediaAsset[],
  graphics: ReadonlyMap<string, { width: number; height: number }>,
): { width: number; height: number } | null {
  if (clip.source.type === "adjustment") return { width: sequence.width, height: sequence.height };
  if (clip.source.type === "shape") return shapeBounds(clip.source, 0);
  const id = clip.props.svg_layer == null ? mediaOf(clip) : null;
  const info = id ? media.find((m) => m.id === id)?.info : null;
  if (info?.width && info.height) {
    const fit = Math.min(sequence.width / info.width, sequence.height / info.height);
    return { width: info.width * fit, height: info.height * fit };
  }
  return graphics.get(clip.id) ?? null;
}
