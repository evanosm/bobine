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
import { drawnPath } from "./maskTools";
import type { Point } from "./motion";
import { applyFrame, type ParentFrame, parentFrameAt, thenFrame, turnBack } from "./parenting";
import { reshapeSteps } from "./pathEdit";
import { type EvaluatedPath, pathAt, type ShapeKind, shapeBounds, toBezierPath } from "./shapes";

export { toBezierPath };

/**
 * Masques (0.6) côté UI : formes rapides, commandes, tracé évalué. Repère des masques (celui de
 * `crates/core/src/masks.rs`) : pixels de séquence à l'échelle 1, origine au centre du calque
 * (image ajustée au cadre pour un média, le cadre pour un calque d'effets). Rust fait foi ; les
 * commandes sont réservées à l'app (Bob ne les voit pas).
 */

/** Les modes d'After Effects, dans son ordre (`MaskMode` de `masks.rs`). */
export const MASK_MODES: MaskMode[] = [
  "none",
  "add",
  "subtract",
  "intersect",
  "lighten",
  "darken",
  "difference",
];
/** `MAX_MASKS_PER_CLIP` de `masks.rs`. */
export const MAX_MASKS = 16;

export type QuickMask = ShapeKind;

/** Sources qui acceptent des masques (`masks::source_takes_masks`). */
export function takesMasks(clip: Clip): boolean {
  const type = clip.source.type;
  return type === "media" || type === "text" || type === "shape" || type === "adjustment";
}

/** Forme rapide aux 3/5 de la taille du calque (polygone, étoile : du petit côté), centrée. */
export function quickMaskPath(kind: QuickMask, base: { width: number; height: number }) {
  const size = { x: Math.round(base.width * 0.6), y: Math.round(base.height * 0.6) };
  const radius = Math.min(size.x, size.y) / 2;
  return toBezierPath(drawnPath({ kind, center: { x: 0, y: 0 }, size, radius }));
}

/**
 * Ajouter ou retirer un sommet d'un masque : TOUTES ses keyframes changent ensemble (même nombre
 * de points), en une transaction (`reshapeSteps`).
 */
export function reshapeMaskCommands(
  clip: string,
  mask: Mask,
  edit: (path: EvaluatedPath) => EvaluatedPath,
): Command_Deserialize[] {
  return reshapeSteps(mask.path, edit).map((step) => ({
    type: "SetMaskPath",
    clip,
    mask: mask.id,
    ...step,
  }));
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

/**
 * Le calque que les outils de dessin masquent : le premier clip choisi d'une piste vidéo qui
 * prend des masques ; `null` (les outils posent alors une forme, comme After Effects sans calque
 * choisi).
 */
export function maskTarget(sequence: Pick<Sequence, "tracks">, selected: readonly string[]) {
  for (const track of sequence.tracks) {
    if (track.kind !== "video") continue;
    const found = track.clips.find((c) => selected.includes(c.id) && takesMasks(c));
    if (found) return found;
  }
  return null;
}

/**
 * Repère d'un masque qui suit un clip (`Mask.parent`, le nul d'une zone suivie, 2026-11-30) : son
 * tracé est dans le repère de ce clip (`frame` : sa position, son échelle, sa rotation, parents et
 * caméra compris, comme `VideoLayer.parent` d'un enfant), lui-même en pixels de séquence du cadre
 * (`seq`). Rust ramène ce tracé dans le repère du calque pour le rendu (`masks::place_followed`).
 */
export function followSpace(frame: ParentFrame, seq: Space): Space {
  return {
    toScreen: (p) => seq.toScreen(applyFrame(frame, p)),
    fromScreen: (p) => {
      const w = seq.fromScreen(p);
      return turnBack(frame, { x: w.x - frame.offset.x, y: w.y - frame.offset.y });
    },
  };
}

/**
 * Repère du clip `parent` vu par un masque qui le suit, à `now` (flicks de la séquence) : son
 * placement puis ses parents (`masks::follow_frame`), puis `camera` (le repère de caméra du
 * calque masqué, comme `playback::layer_for`). `null` si le clip n'est plus là.
 */
export function followFrameAt(
  sequence: Sequence,
  parent: string,
  now: number,
  camera: ParentFrame,
): ParentFrame | null {
  const followed = sequence.tracks.flatMap((t) => t.clips).find((c) => c.id === parent);
  if (!followed) return null;
  // Le repère qu'aurait un enfant de ce clip : `parentFrameAt` d'un clip dont il est le parent.
  const probe: Clip = { ...followed, props: { ...followed.props, parent } };
  return thenFrame(parentFrameAt(sequence, probe, now), camera);
}

/** Lier (ou délier avec `null`) le masque `mask` de `clip` à un clip : l'image reste en place à `at`. */
export function maskParentCommand(
  clip: string,
  mask: string,
  parent: string | null,
  at: number | null,
): Command_Deserialize {
  return { type: "SetMaskParent", clip, mask, parent, at };
}
