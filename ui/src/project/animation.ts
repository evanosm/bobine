import type { Animatable, Clip, Keyframe, PropPath, Vec2 } from "../bindings";
import { ease } from "./easings";
import { effectProp, isEffectProp, isTextAnimatorProp, propKey, textAnimatorProp } from "./props";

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
  return [...ANIMATABLE, ...animators, ...path, ...effects];
}
