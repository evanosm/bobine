import type { Clip, Command_Deserialize, Easing, PropPath, Vec2 } from "../../bindings";
import { keysOf } from "../../project/animation";
import { asBezier, ease } from "../../project/easings";

/**
 * Éditeur de courbe valeur / temps (audit 04, n° 5, façon Graph Editor d'After Effects) : la
 * valeur d'une propriété le long du clip. Fonctions PURES, testées : canaux, échantillons, bornes,
 * poignées d'easing et commandes d'un déplacement. Le temps est en flicks relatifs au clip.
 */

export type Axis = "x" | "y" | null;
export type GraphKey = { time: number; value: number; easing: Easing };
/** Une courbe : une propriété simple, ou un axe d'une propriété à deux valeurs. */
export type Channel = { axis: Axis; keys: GraphKey[] };
export type Bounds = { t0: number; t1: number; v0: number; v1: number };

/** Ordonnées permises aux poignées, comme l'éditeur d'easing (dépassement compris). */
const Y_MIN = -2;
const Y_MAX = 3;

export function channelsOf(clip: Clip, prop: PropPath): Channel[] {
  const keys = keysOf(clip, prop);
  if (keys.length === 0) return [];
  const first = keys[0]?.value;
  if (typeof first === "object" && first !== null) {
    return (["x", "y"] as const).map((axis) => ({
      axis,
      keys: keys.map((k) => ({
        time: k.time,
        value: (k.value as Vec2)[axis] ?? 0,
        easing: k.easing,
      })),
    }));
  }
  return [
    {
      axis: null,
      keys: keys.map((k) => ({
        time: k.time,
        value: (k.value as number | null) ?? 0,
        easing: k.easing,
      })),
    },
  ];
}

/** Valeur du canal à l'instant `time` (même calcul que le moteur entre deux keyframes). */
export function valueAt(keys: GraphKey[], time: number): number {
  const first = keys[0];
  const last = keys[keys.length - 1];
  if (!first || !last) return 0;
  if (time <= first.time) return first.value;
  if (time >= last.time) return last.value;
  const next = keys.findIndex((k) => k.time > time);
  const a = keys[next - 1];
  const b = keys[next];
  if (!a || !b) return last.value;
  if (a.easing.type === "hold") return a.value;
  const p = ease(a.easing, (time - a.time) / Math.max(1, b.time - a.time));
  return a.value + (b.value - a.value) * p;
}

/** Points (temps, valeur) de la courbe, `perSegment` par intervalle entre deux keyframes. */
export function sampleChannel(keys: GraphKey[], perSegment = 32): [number, number][] {
  const points: [number, number][] = [];
  keys.forEach((a, i) => {
    const b = keys[i + 1];
    points.push([a.time, a.value]);
    if (!b) return;
    if (a.easing.type === "hold") {
      points.push([b.time, a.value]);
      return;
    }
    for (let s = 1; s < perSegment; s++) {
      const p = s / perSegment;
      points.push([
        a.time + (b.time - a.time) * p,
        a.value + (b.value - a.value) * ease(a.easing, p),
      ]);
    }
  });
  return points;
}

/** Cadre qui contient toutes les courbes, avec une marge de 10 % en valeur. */
export function boundsOf(channels: Channel[], duration: number, oneSecond: number): Bounds {
  const keys = channels.flatMap((c) => c.keys);
  const values = channels.flatMap((c) => sampleChannel(c.keys, 16).map(([, v]) => v));
  if (keys.length === 0 || values.length === 0) return { t0: 0, t1: duration, v0: 0, v1: 1 };
  let t0 = Math.min(...keys.map((k) => k.time));
  let t1 = Math.max(...keys.map((k) => k.time));
  if (t1 - t0 < oneSecond / 4) {
    t0 = Math.max(0, t0 - oneSecond / 2);
    t1 = Math.min(duration, t1 + oneSecond / 2);
  }
  const margin = (t1 - t0) * 0.04;
  let v0 = Math.min(...values);
  let v1 = Math.max(...values);
  const span = v1 - v0;
  const pad = span > 1e-9 ? span * 0.1 : Math.max(Math.abs(v0) * 0.1, 0.5);
  v0 -= pad;
  v1 += pad;
  return { t0: Math.max(0, t0 - margin), t1: Math.min(duration, t1 + margin), v0, v1 };
}

/**
 * Poignées d'easing d'un segment, en (temps, valeur) : `null` si la courbe n'est pas une
 * Bézier (maintien, ressort) ou si la valeur ne change pas (rien à régler en hauteur).
 */
export function handlesOf(
  a: GraphKey,
  b: GraphKey,
): { p1: [number, number]; p2: [number, number] } | null {
  const bz = asBezier(a.easing);
  const dv = b.value - a.value;
  if (!bz || Math.abs(dv) < 1e-9) return null;
  const dt = b.time - a.time;
  return {
    p1: [a.time + bz.x1 * dt, a.value + bz.y1 * dv],
    p2: [a.time + bz.x2 * dt, a.value + bz.y2 * dv],
  };
}

/** Nouvel easing quand on glisse la poignée `which` d'un segment jusqu'à (temps, valeur). */
export function easingFromHandle(
  a: GraphKey,
  b: GraphKey,
  which: 1 | 2,
  time: number,
  value: number,
): Easing {
  const bz = asBezier(a.easing) ?? { x1: 0.42, y1: 0, x2: 0.58, y2: 1 };
  const dt = Math.max(1, b.time - a.time);
  const dv = b.value - a.value || 1;
  const round = (v: number) => Math.round(v * 1000) / 1000;
  const x = round(Math.min(1, Math.max(0, (time - a.time) / dt)));
  const y = round(Math.min(Y_MAX, Math.max(Y_MIN, (value - a.value) / dv)));
  return which === 1
    ? { type: "bezier", x1: x, y1: y, x2: bz.x2, y2: bz.y2 }
    : { type: "bezier", x1: bz.x1, y1: bz.y1, x2: x, y2: y };
}

/**
 * Instant permis pour la keyframe `index` glissée à `time` : aligné sur une image, entre ses
 * voisines (au moins une image d'écart, l'ordre ne change jamais) et dans le clip.
 */
export function clampKeyTime(
  keys: GraphKey[],
  index: number,
  time: number,
  frame: number,
  duration: number,
): number {
  const prev = keys[index - 1];
  const next = keys[index + 1];
  const lo = prev ? prev.time + frame : 0;
  const hi = next ? next.time - frame : duration;
  const snapped = Math.round(time / frame) * frame;
  return Math.min(hi, Math.max(lo, snapped));
}

/** Valeur complète d'une keyframe après le changement d'un axe. */
function newValue(clip: Clip, prop: PropPath, time: number, axis: Axis, value: number) {
  if (axis === null) return value;
  const key = keysOf(clip, prop).find((k) => k.time === time);
  const old = (key?.value ?? { x: 0, y: 0 }) as Vec2;
  return axis === "x" ? { x: value, y: old.y ?? 0 } : { x: old.x ?? 0, y: value };
}

/**
 * Commandes d'un déplacement de keyframe : d'abord dans le temps (`MoveKeyframes`), puis sa
 * valeur au nouvel instant (`SetKeyframe` sans easing : elle garde sa courbe). Une transaction.
 */
export function moveKeyCommands(
  clip: Clip,
  prop: PropPath,
  axis: Axis,
  key: GraphKey,
  time: number,
  value: number,
): Command_Deserialize[] {
  const list: Command_Deserialize[] = [];
  if (time !== key.time)
    list.push({
      type: "MoveKeyframes",
      keys: [{ clip: clip.id, prop, time: key.time }],
      delta: time - key.time,
    });
  if (Math.abs(value - key.value) > 1e-9)
    list.push({
      type: "SetKeyframe",
      clip: clip.id,
      prop,
      time,
      value: newValue(clip, prop, key.time, axis, value),
      easing: null,
    });
  return list;
}
