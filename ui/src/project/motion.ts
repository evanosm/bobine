import type { Animatable, Clip, Keyframe } from "../bindings";
import { ease } from "./easings";
import { interpolate } from "./spatial";

/**
 * Valeurs animées d'un clip (V7), évaluées comme `crates/core/src/animation.rs`. Repère : pixels
 * de séquence, origine au CENTRE du cadre, y vers le bas.
 */
export type Point = { x: number; y: number };

/**
 * Valeur d'une propriété à l'instant `t` (flicks, relatif au clip). `mix` reçoit aussi les deux
 * keyframes : une position suit ses tangentes spatiales (0.6).
 */
export function lerpAt<T, V>(
  anim: Animatable<T>,
  t: number,
  read: (v: T) => V,
  mix: (a: V, b: V, k: number, ka: Keyframe<T>, kb: Keyframe<T>) => V,
  fallback: V,
): V {
  if (anim.type === "static") return read(anim.value);
  const keys = anim.value;
  const first = keys[0];
  if (!first) return fallback;
  if (t <= first.time) return read(first.value);
  for (let i = 0; i + 1 < keys.length; i++) {
    const a = keys[i];
    const b = keys[i + 1];
    if (!a || !b || t >= b.time) continue;
    // Même courbe que le rendu (`animation.rs`) : l'easing de la keyframe de départ. Sans elle,
    // le rectangle de sélection décrochait de l'image pendant un mouvement animé.
    const progress = (t - a.time) / Math.max(1, b.time - a.time);
    return mix(read(a.value), read(b.value), ease(a.easing, progress), a, b);
  }
  return read((keys.at(-1) ?? first).value);
}

/** Nombre animé (les flottants non finis arrivent en `null` depuis Rust). */
export function numberAt(anim: Animatable<number | null>, t: number): number {
  return lerpAt(
    anim,
    t,
    (v) => v ?? 0,
    (a, b, k) => a + (b - a) * k,
    0,
  );
}

/** Vecteur animé (position : sur sa courbe spatiale s'il a des tangentes, 0.6). */
export function vecAt(anim: Animatable<{ x: number | null; y: number | null }>, t: number): Point {
  return lerpAt(
    anim,
    t,
    (v): Point => ({ x: v.x ?? 0, y: v.y ?? 0 }),
    (a, b, k, ka, kb) => interpolate(a, ka.tangents, b, kb.tangents, k),
    { x: 0, y: 0 },
  );
}

// --- Mouvement d'un clip ---------------------------------------------------------------

export type Motion = {
  position: Point;
  scale: number;
  scaleXy: Point;
  rotation: number;
  /** Pivot de l'échelle et de la rotation, depuis le centre du clip, en pixels de la source. */
  anchor: Point;
};

/** Transform d'un clip à `local` (flicks relatifs à son début). */
export function motionAt(clip: Clip, local: number): Motion {
  const t = clip.props.transform;
  return {
    position: vecAt(t.position, local),
    scale: numberAt(t.scale, local),
    scaleXy: t.scale_xy ? vecAt(t.scale_xy, local) : { x: 1, y: 1 },
    rotation: numberAt(t.rotation, local),
    anchor: { x: t.anchor?.x ?? 0, y: t.anchor?.y ?? 0 },
  };
}
