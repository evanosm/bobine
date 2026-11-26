import type { Clip } from "../bindings";

/**
 * Échelle non uniforme (V7) : `scale_xy` multiplie `scale` (largeur, hauteur). Neutre = (1, 1)
 * partout, y compris à chaque keyframe.
 */
export function hasScaleXy(clip: Clip): boolean {
  const anim = clip.props.transform.scale_xy;
  if (!anim) return false;
  const off = (v: { x: number | null; y: number | null }) =>
    Math.abs((v.x ?? 1) - 1) > 1e-6 || Math.abs((v.y ?? 1) - 1) > 1e-6;
  return anim.type === "static" ? off(anim.value) : anim.value.some((k) => off(k.value));
}
