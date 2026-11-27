import type { Clip, Easing, Rational, Tangents } from "../../bindings";

type Point = { x: number; y: number };

import { ease } from "../../project/easings";
import { interpolate, segmentOf } from "../../project/spatial";
import { FLICKS_PER_SECOND } from "../../time";

/**
 * Animation du calque choisi dans le viewer (0.6-A) : état d'auto-key et chemin de mouvement de
 * `position`. Fonctions PURES, testées ; les points sont dans le repère de la séquence (pixels,
 * origine au centre), le composant les passe à l'écran.
 */

/** Propriétés que les gestes du viewer modifient. */
const GESTURE_PROPS = ["position", "scale", "rotation"] as const;

/**
 * Auto-key : `null` si aucune propriété des gestes n'est animée (un geste change la valeur
 * fixe) ; sinon `"on"` quand la tête de lecture est sur une de leurs keyframes, `"off"` quand
 * un geste en posera une nouvelle.
 */
export function autoKeyState(clip: Clip, local: number, fps: Rational): "on" | "off" | null {
  const halfFrame = (FLICKS_PER_SECOND * fps.den) / fps.num / 2;
  let animated = false;
  for (const prop of GESTURE_PROPS) {
    const anim = clip.props.transform[prop];
    if (anim.type !== "keyframed") continue;
    animated = true;
    if (anim.value.some((k) => Math.abs(k.time - local) <= halfFrame)) return "on";
  }
  return animated ? "off" : null;
}

/** Une keyframe de position sur le chemin : son instant (flicks, relatif au clip), son point et
 * ses tangentes spatiales (0.6, relatives au point, `null` = ligne droite). */
export type PathKey = { time: number; at: Point; easing: Easing; tangents: Tangents | null };

/** Les keyframes de position visibles (dans le clip), `[]` si la position n'est pas animée. */
export function pathKeys(clip: Clip): PathKey[] {
  const anim = clip.props.transform.position;
  if (anim.type !== "keyframed") return [];
  return anim.value
    .filter((k) => k.time >= 0 && k.time <= clip.duration)
    .map((k) => ({
      time: k.time,
      at: { x: k.value.x ?? 0, y: k.value.y ?? 0 },
      easing: k.easing,
      tangents: k.tangents ?? null,
    }));
}

/**
 * Un point par image le long du chemin : leur espacement montre la vitesse (serrés = lent),
 * comme les pointillés d'After Effects. Le chemin suit les tangentes spatiales (même calcul que
 * le rendu, `project/spatial.ts`) ; l'easing règle le rythme le long du chemin.
 */
export function pathDots(keys: PathKey[], fps: Rational, max = 600): Point[] {
  const frame = (FLICKS_PER_SECOND * fps.den) / fps.num;
  const dots: Point[] = [];
  keys.forEach((a, i) => {
    const b = keys[i + 1];
    if (!b || a.easing.type === "hold") return;
    const span = b.time - a.time;
    const steps = Math.max(1, Math.round(span / frame));
    for (let s = 1; s < steps && dots.length < max; s++) {
      dots.push(interpolate(a.at, a.tangents, b.at, b.tangents, ease(a.easing, s / steps)));
    }
  });
  return dots;
}

/**
 * Le tracé du chemin : un morceau par segment, droit ou Bézier (points de contrôle absolus).
 * `map` passe un point à l'écran (une transformation affine garde la forme d'une Bézier).
 */
export function pathD(keys: PathKey[], map: (p: Point) => Point): string {
  const f = (p: Point) => {
    const q = map(p);
    return `${q.x.toFixed(1)},${q.y.toFixed(1)}`;
  };
  const first = keys[0];
  if (!first) return "";
  const parts = [`M${f(first.at)}`];
  keys.forEach((a, i) => {
    const b = keys[i + 1];
    if (!b) return;
    const s = segmentOf(a.at, a.tangents, b.at, b.tangents);
    parts.push(s ? `C${f(s.p1)} ${f(s.p2)} ${f(s.p3)}` : `L${f(b.at)}`);
  });
  return parts.join(" ");
}

/** Une poignée de tangente : l'entrée (`in`) ou la sortie (`out`) d'une keyframe. */
export type Side = "in" | "out";

/**
 * Tangentes après avoir tiré la poignée `side` jusqu'au décalage `to` (relatif au point). Par
 * défaut l'autre poignée reste dans l'axe, à sa longueur (un chemin lisse) ; `broken` (Alt) la
 * laisse où elle est. Une keyframe sans tangentes en reçoit deux symétriques.
 */
export function draggedTangents(
  current: Tangents | null,
  side: Side,
  to: Point,
  broken: boolean,
): Tangents {
  const zero = { x: 0, y: 0 };
  const inH = { x: current?.in_handle.x ?? 0, y: current?.in_handle.y ?? 0 };
  const outH = { x: current?.out_handle.x ?? 0, y: current?.out_handle.y ?? 0 };
  const other = side === "out" ? inH : outH;
  let mirrored = other;
  if (!broken) {
    const len = Math.hypot(to.x, to.y);
    const keep = Math.hypot(other.x, other.y) || len;
    mirrored = len > 1e-6 ? { x: (-to.x / len) * keep, y: (-to.y / len) * keep } : zero;
  }
  const round = (p: Point) => ({ x: Math.round(p.x * 10) / 10, y: Math.round(p.y * 10) / 10 });
  return side === "out"
    ? { in_handle: round(mirrored), out_handle: round(to) }
    : { in_handle: round(to), out_handle: round(mirrored) };
}
