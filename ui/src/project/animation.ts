import type { Animatable, Clip, Keyframe, MaskParam, PropPath, Vec2 } from "../bindings";
import { ease } from "./easings";
import {
  behaviorProp,
  effectProp,
  isBehaviorProp,
  isEffectProp,
  isLayoutPaddingProp,
  isMaskProp,
  isTextAnimatorProp,
  layoutPaddingProp,
  maskProp,
  propKey,
  textAnimatorProp,
} from "./props";

/**
 * Lecture des animations d'un clip (V5), sans état ni IPC : utilisé par la géométrie et le
 * dessin de la timeline comme par les opérations sur les keyframes (`keyframes.ts`).
 */

/** Propriétés animables, dans l'ordre des lignes sous un clip. */
export const ANIMATABLE: PropPath[] = [
  "position",
  "scale",
  "scale_xy",
  "rotation",
  "opacity",
  "text_reveal",
  "volume_db",
];

export type AnyKey = Keyframe<number | null> | Keyframe<Vec2>;

/** Animation d'une propriété du clip, `null` si le clip n'a pas cette propriété. */
export function animOf(
  clip: Clip,
  prop: PropPath,
): Animatable<number | null> | Animatable<Vec2> | null {
  if (isTextAnimatorProp(prop)) {
    return animatorAnim(clip, prop.text_animator.animator, prop.text_animator.param);
  }
  if (isEffectProp(prop)) {
    const effect = (clip.props.effects ?? []).find((e) => e.id === prop.effect.effect);
    return effect?.params[prop.effect.param] ?? null;
  }
  // Paramètre d'un comportement (0.6) : absent = sa valeur par défaut, sans animation.
  if (isBehaviorProp(prop)) {
    const behavior = (clip.props.behaviors ?? []).find((b) => b.id === prop.behavior.behavior);
    return behavior?.params?.[prop.behavior.param] ?? null;
  }
  // Réglage d'un masque (0.6) : absent du JSON = sa valeur par défaut, sans animation. Le tracé
  // n'est ni un nombre ni un vecteur : il se lit par `maskPathAt`.
  if (isMaskProp(prop)) {
    const mask = (clip.props.masks ?? []).find((m) => m.id === prop.mask.mask);
    const param = prop.mask.param;
    if (!mask || param === "path") return null;
    return mask[param] ?? null;
  }
  const group = groupAnim(clip, prop);
  if (group) return group;
  const shape = shapeAnim(clip, prop);
  if (shape) return shape;
  switch (prop) {
    case "volume_db":
      return clip.props.volume_db;
    case "opacity":
      return clip.props.opacity;
    case "position":
      return clip.props.transform.position;
    case "scale":
      return clip.props.transform.scale;
    case "scale_xy":
      return clip.props.transform.scale_xy ?? null;
    case "rotation":
      return clip.props.transform.rotation;
    case "text_reveal":
      return clip.source.type === "text" ? (clip.source.reveal ?? null) : null;
    case "text_path_offset":
      return clip.source.type === "text" ? (clip.source.path?.offset ?? null) : null;
    default:
      return null;
  }
}

/**
 * Animation d'une propriété de forme (0.6), comme `shapes::anim_mut`. Le tracé libre
 * (`shape_path`) n'est pas un nombre : il n'a pas de ligne de valeurs ici.
 */
function shapeAnim(
  clip: Clip,
  prop: PropPath,
): Animatable<number | null> | Animatable<Vec2> | null {
  if (clip.source.type !== "shape") return null;
  const { geometry: g, stroke, trim } = clip.source;
  switch (prop) {
    case "shape_size":
      return g.kind === "rectangle" || g.kind === "ellipse" ? g.size : null;
    case "corner_radius":
      return g.kind === "rectangle" ? (g.corner_radius ?? null) : null;
    case "shape_radius":
      return g.kind === "polygon" || g.kind === "star" ? g.radius : null;
    case "inner_radius":
      return g.kind === "star" ? g.inner_radius : null;
    case "stroke_width":
      return stroke?.width ?? null;
    case "trim_start":
      return trim?.start ?? STATIC_ZERO;
    case "trim_end":
      return trim?.end ?? STATIC_ONE;
    case "trim_offset":
      return trim?.offset ?? STATIC_ZERO;
    default:
      return null;
  }
}

const STATIC_ZERO: Animatable<number | null> = { type: "static", value: 0 };
const STATIC_ONE: Animatable<number | null> = { type: "static", value: 1 };

/** Propriétés de forme animables, dans l'ordre des lignes (`shapes::animatable_props`). */
export const SHAPE_PROPS: PropPath[] = [
  "shape_size",
  "corner_radius",
  "shape_radius",
  "inner_radius",
  "stroke_width",
  "trim_start",
  "trim_end",
  "trim_offset",
];

/** Animation d'une propriété de groupe (0.6-G), comme `groups::anim_mut`. */
function groupAnim(clip: Clip, prop: PropPath): Animatable<number | null> | null {
  if (clip.source.type !== "group") return null;
  const { layout, background } = clip.source;
  if (isLayoutPaddingProp(prop)) {
    return layout ? (layout.padding?.[prop.layout_padding.side] ?? STATIC_ZERO) : null;
  }
  switch (prop) {
    case "layout_gap":
      return layout ? (layout.gap ?? STATIC_ZERO) : null;
    case "group_corner_radius":
      return background ? (background.corner_radius ?? STATIC_ZERO) : null;
    default:
      return null;
  }
}

/** Propriétés de groupe animables, dans l'ordre des lignes (`groups::animatable_props`). */
export const GROUP_PROPS: PropPath[] = [
  "layout_gap",
  layoutPaddingProp("top"),
  layoutPaddingProp("right"),
  layoutPaddingProp("bottom"),
  layoutPaddingProp("left"),
  "group_corner_radius",
];

/** Vrai pour une propriété de groupe (évaluée dans l'UI, comme les formes). */
export function isGroupProp(prop: PropPath): boolean {
  return GROUP_PROPS.some((p) => propKey(p) === propKey(prop));
}
/** Animation d'un paramètre d'animateur de texte (0.3). */
function animatorAnim(
  clip: Clip,
  animator: string,
  param: string,
): Animatable<number | null> | Animatable<Vec2> | null {
  if (clip.source.type !== "text") return null;
  const a = (clip.source.animators ?? []).find((x) => x.id === animator);
  if (!a) return null;
  switch (param) {
    case "start":
      return a.start ?? null;
    case "end":
      return a.end ?? null;
    case "offset":
      return a.offset ?? null;
    case "amount":
      return a.amount ?? null;
    case "opacity":
      return a.opacity ?? null;
    case "scale":
      return a.scale ?? null;
    case "rotation":
      return a.rotation ?? null;
    case "blur":
      return a.blur ?? null;
    case "tracking":
      return a.tracking ?? null;
    case "position":
      return a.position ?? null;
    default:
      return null;
  }
}

export function keysOf(clip: Clip, prop: PropPath): AnyKey[] {
  // Tracé d'un masque (2026-11-29) : pas une valeur de nombre, mais ses keyframes ont une ligne
  // sous le clip (losanges à leurs instants, déplacés par les commandes de keyframes).
  if (isMaskProp(prop) && prop.mask.param === "path") {
    const mask = (clip.props.masks ?? []).find((m) => m.id === prop.mask.mask);
    return mask?.path.type === "keyframed"
      ? mask.path.value.map((k) => ({ ...k, value: null }))
      : [];
  }
  const anim = animOf(clip, prop);
  return anim?.type === "keyframed" ? (anim.value as AnyKey[]) : [];
}

/** Propriétés animées du clip (au moins une keyframe), dans l'ordre des lignes. */
export function animatedProps(clip: Clip): PropPath[] {
  return allProps(clip).filter((prop) => keysOf(clip, prop).length > 0);
}

/** Clé texte d'une keyframe (sélection, aperçu d'un glissement). */
export function refKey(ref: { clip: string; prop: PropPath; time: number }): string {
  return `${ref.clip}|${propKey(ref.prop)}|${ref.time}`;
}

/**
 * Trajectoire de la position (V5, viewer du layout Keyframes) : la position échantillonnée
 * sur toute l'animation avec la vraie courbe d'easing (même calcul que le rendu), et la
 * position de chaque keyframe. `null` si la position n'est pas animée (au moins 2 keyframes).
 */
export function trajectory(clip: Clip, steps = 96): { path: Vec2[]; keys: Vec2[] } | null {
  const keys = keysOf(clip, "position") as Keyframe<Vec2>[];
  if (keys.length < 2) return null;
  const vec = (v: Vec2) => ({ x: v.x ?? 0, y: v.y ?? 0 });
  const first = keys[0];
  const last = keys[keys.length - 1];
  if (!first || !last) return null;
  const path: Vec2[] = [];
  for (let i = 0; i <= steps; i++) {
    const time = first.time + ((last.time - first.time) * i) / steps;
    const next = keys.findIndex((k) => k.time > time);
    const a = next <= 0 ? last : keys[next - 1];
    const b = next <= 0 ? last : keys[next];
    if (!a || !b) continue;
    const span = Math.max(1, b.time - a.time);
    const p = a === b ? 0 : ease(a.easing, (time - a.time) / span);
    const va = vec(a.value);
    const vb = vec(b.value);
    path.push({ x: va.x + (vb.x - va.x) * p, y: va.y + (vb.y - va.y) * p });
  }
  return { path, keys: keys.map((k) => vec(k.value)) };
}

/** Lignes d'un masque sous le clip déplié : son tracé, puis ses réglages. */
const MASK_LANE_PARAMS: MaskParam[] = ["path", "feather", "opacity", "expansion"];

/** Toutes les propriétés animables du clip : `ANIMATABLE`, puis celles de ses animateurs de texte. */
export function allProps(clip: Clip): PropPath[] {
  // Animateurs de texte et tracé (0.3).
  const text = clip.source.type === "text" ? clip.source : null;
  const animators = (text?.animators ?? []).flatMap((a) =>
    [
      "start",
      "end",
      "offset",
      "amount",
      "opacity",
      "scale",
      "rotation",
      "blur",
      "tracking",
      "position",
    ].map((param) => textAnimatorProp(a.id, param)),
  );
  const path: PropPath[] = text?.path ? ["text_path_offset"] : [];
  // Paramètres des effets (0.5) présents dans la pile.
  const effects = (clip.props.effects ?? []).flatMap((e) =>
    Object.keys(e.params).map((param) => effectProp(e.id, param)),
  );
  // Forme et comportements (0.6).
  const shape = SHAPE_PROPS.filter((prop) => shapeAnim(clip, prop) !== null);
  const behaviors = (clip.props.behaviors ?? []).flatMap((b) =>
    Object.keys(b.params ?? {}).map((param) => behaviorProp(b.id, param)),
  );
  const group = GROUP_PROPS.filter((prop) => groupAnim(clip, prop) !== null);
  // Masques (2026-11-29) : leur tracé et leurs réglages ont une ligne sous le clip déplié.
  const masks = (clip.props.masks ?? []).flatMap((m) =>
    MASK_LANE_PARAMS.map((param) => maskProp(m.id, param)),
  );
  return [
    ...ANIMATABLE,
    ...animators,
    ...path,
    ...effects,
    ...shape,
    ...group,
    ...behaviors,
    ...masks,
  ];
}
