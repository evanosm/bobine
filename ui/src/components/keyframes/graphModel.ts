import type { Clip, Command_Deserialize, Easing, PropPath, Tangents, Vec2 } from "../../bindings";
import { keysOf } from "../../project/animation";
import { asBezier, bezierFromInfluence, ease, easeSlope, influenceOf } from "../../project/easings";
import { interpolate, type Point, pathLength } from "../../project/spatial";
import { FLICKS_PER_SECOND } from "../../time";

/**
 * Éditeur de courbe valeur / temps (audit 04, n° 5, façon Graph Editor d'After Effects) : la
 * valeur d'une propriété le long du clip. Fonctions PURES, testées : canaux, échantillons, bornes,
 * poignées d'easing et commandes d'un déplacement. Le temps est en flicks relatifs au clip.
 */

export type Axis = "x" | "y" | null;
/**
 * Une keyframe d'une courbe. Sur un axe de la position, `point` (l'autre axe) et `tangents` :
 * le chemin peut être courbe (0.6), chaque axe se lit alors sur la courbe spatiale.
 */
export type GraphKey = {
  time: number;
  value: number;
  easing: Easing;
  point?: Point;
  tangents?: Tangents | null;
};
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
      keys: keys.map((k) => {
        const v = k.value as Vec2;
        const key: GraphKey = { time: k.time, value: v[axis] ?? 0, easing: k.easing };
        if (k.tangents) {
          key.point = { x: v.x ?? 0, y: v.y ?? 0 };
          key.tangents = k.tangents;
        }
        return key;
      }),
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

/**
 * Valeur d'un axe entre deux keyframes quand l'easing vaut `p` : sur la courbe spatiale si la
 * position a des tangentes (la valeur de l'axe, peut-être en cours de geste, remplace la sienne).
 */
function between(a: GraphKey, b: GraphKey, axis: Axis, p: number): number {
  if (axis && a.point && b.point && (a.tangents || b.tangents)) {
    const pa = { ...a.point, [axis]: a.value };
    const pb = { ...b.point, [axis]: b.value };
    return interpolate(pa, a.tangents, pb, b.tangents, p)[axis];
  }
  return a.value + (b.value - a.value) * p;
}

/** Valeur du canal à l'instant `time` (même calcul que le moteur entre deux keyframes). */
export function valueAt(keys: GraphKey[], time: number, axis: Axis = null): number {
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
  return between(a, b, axis, p);
}

/** Points (temps, valeur) de la courbe, `perSegment` par intervalle entre deux keyframes. */
export function sampleChannel(
  keys: GraphKey[],
  perSegment = 32,
  axis: Axis = null,
): [number, number][] {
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
      points.push([a.time + (b.time - a.time) * p, between(a, b, axis, ease(a.easing, p))]);
    }
  });
  return points;
}

/** Cadre qui contient toutes les courbes, avec une marge de 10 % en valeur. */
export function boundsOf(channels: Channel[], duration: number, oneSecond: number): Bounds {
  const keys = channels.flatMap((c) => c.keys);
  const values = channels.flatMap((c) => sampleChannel(c.keys, 16, c.axis).map(([, v]) => v));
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
 * Commandes d'un déplacement de keyframes (une ou plusieurs, 0.6) de `dt` flicks et `dv` en
 * valeur sur l'axe `axis` : d'abord dans le temps (`MoveKeyframes`), puis leurs valeurs au nouvel
 * instant (`SetKeyframe` sans easing : elles gardent leur courbe). Une transaction.
 */
export function moveKeyCommands(
  clip: Clip,
  prop: PropPath,
  axis: Axis,
  keys: GraphKey[],
  indices: number[],
  dt: number,
  dv: number,
): Command_Deserialize[] {
  const chosen = indices.flatMap((i) => (keys[i] ? [keys[i]] : []));
  const list: Command_Deserialize[] = [];
  if (chosen.length === 0) return list;
  if (dt !== 0)
    list.push({
      type: "MoveKeyframes",
      keys: chosen.map((k) => ({ clip: clip.id, prop, time: k.time })),
      delta: dt,
    });
  if (Math.abs(dv) > 1e-9)
    for (const k of chosen)
      list.push({
        type: "SetKeyframe",
        clip: clip.id,
        prop,
        time: k.time + dt,
        value: newValue(clip, prop, k.time, axis, k.value + dv),
        easing: null,
      });
  return list;
}

/**
 * Décalage permis (flicks) pour un bloc de keyframes glissé de `delta` (sélection multiple,
 * 0.6) : un nombre entier d'images, dans le clip, sans passer sur une keyframe non choisie
 * (au moins une image d'écart, l'ordre ne change jamais).
 */
export function clampBlockDelta(
  keys: GraphKey[],
  indices: number[],
  delta: number,
  frame: number,
  duration: number,
): number {
  const chosen = indices.flatMap((i) => (keys[i] ? [keys[i]] : []));
  let lo = Number.NEGATIVE_INFINITY;
  let hi = Number.POSITIVE_INFINITY;
  for (const k of chosen) {
    lo = Math.max(lo, -k.time);
    hi = Math.min(hi, duration - k.time);
  }
  keys.forEach((u, i) => {
    if (indices.includes(i)) return;
    for (const k of chosen) {
      if (u.time < k.time) lo = Math.max(lo, u.time - k.time + frame);
      else hi = Math.min(hi, u.time - k.time - frame);
    }
  });
  lo = Math.ceil(lo / frame) * frame;
  hi = Math.floor(hi / frame) * frame;
  if (lo > hi) return 0;
  const clamped = Math.min(hi, Math.max(lo, Math.round(delta / frame) * frame));
  return clamped === 0 ? 0 : clamped; // jamais -0
}

/** Les rangs (dans `keys`) des keyframes choisies, d'après les instants de la sélection. */
export function selectedIndices(keys: GraphKey[], times: number[]): number[] {
  return keys.flatMap((k, i) => (times.includes(k.time) ? [i] : []));
}

/** Les rangs des keyframes dans le rectangle [t0, t1] × [v0, v1] (données du graphe). */
export function keysInRect(
  channels: Channel[],
  t0: number,
  t1: number,
  v0: number,
  v1: number,
): number[] {
  const [ta, tb] = t0 < t1 ? [t0, t1] : [t1, t0];
  const [va, vb] = v0 < v1 ? [v0, v1] : [v1, v0];
  const hit = new Set<number>();
  for (const ch of channels)
    ch.keys.forEach((k, i) => {
      if (k.time >= ta && k.time <= tb && k.value >= va && k.value <= vb) hit.add(i);
    });
  return [...hit].sort((a, b) => a - b);
}

// ---------------------------------------------------------------------------------------
// Graphe de vitesse (0.6-A) : la vitesse de la propriété, poignées d'influence par keyframe
// ---------------------------------------------------------------------------------------

/**
 * Un segment entre deux keyframes : de `a` à `b` (flicks relatifs au clip), son easing (celui de
 * la keyframe de gauche) et sa vitesse moyenne `rate` en unités par seconde. Une propriété à deux
 * valeurs (position) suit son chemin (droit, ou courbe avec des tangentes) : sa vitesse est la longueur du
 * déplacement, signée par la courbe (négative quand un dépassement revient en arrière).
 */
export type SpeedSegment = { a: number; b: number; easing: Easing; rate: number };

export function speedSegments(clip: Clip, prop: PropPath): SpeedSegment[] {
  const keys = keysOf(clip, prop);
  const segments: SpeedSegment[] = [];
  keys.forEach((k, i) => {
    const next = keys[i + 1];
    if (!next || next.time <= k.time) return;
    const vec = (v: unknown): Point => ({ x: (v as Vec2).x ?? 0, y: (v as Vec2).y ?? 0 });
    // Position : longueur du CHEMIN (courbe si la keyframe a des tangentes, 0.6).
    const delta =
      typeof k.value === "object" && k.value !== null
        ? pathLength(vec(k.value), k.tangents, vec(next.value), next.tangents)
        : ((next.value as number | null) ?? 0) - ((k.value as number | null) ?? 0);
    const seconds = (next.time - k.time) / FLICKS_PER_SECOND;
    segments.push({ a: k.time, b: next.time, easing: k.easing, rate: delta / seconds });
  });
  return segments;
}

/** Vitesse (unités par seconde) dans un segment, à l'instant `time` (flicks). */
export function speedAt(seg: SpeedSegment, time: number): number {
  return seg.rate * easeSlope(seg.easing, (time - seg.a) / (seg.b - seg.a));
}

/** Points (temps, vitesse) d'un segment : un tracé par segment (la vitesse saute aux keyframes). */
export function sampleSpeed(seg: SpeedSegment, steps = 32): [number, number][] {
  const points: [number, number][] = [];
  for (let s = 0; s <= steps; s++) {
    const time = seg.a + ((seg.b - seg.a) * s) / steps;
    points.push([time, speedAt(seg, time)]);
  }
  return points;
}

/** Cadre du graphe de vitesse : toutes les vitesses et le zéro, marge de 10 %. */
export function speedBounds(segments: SpeedSegment[], duration: number): Bounds {
  const first = segments[0];
  const last = segments[segments.length - 1];
  if (!first || !last) return { t0: 0, t1: duration, v0: -1, v1: 1 };
  const speeds = [0, ...segments.flatMap((seg) => sampleSpeed(seg, 16).map(([, v]) => v))];
  for (const seg of segments) {
    const h = speedHandles(seg);
    if (h) speeds.push(h.out[1], h.in[1]);
  }
  const v0 = Math.min(...speeds);
  const v1 = Math.max(...speeds);
  const pad = v1 - v0 > 1e-9 ? (v1 - v0) * 0.1 : 1;
  const margin = (last.b - first.a) * 0.04;
  return {
    t0: Math.max(0, first.a - margin),
    t1: Math.min(duration, last.b + margin),
    v0: v0 - pad,
    v1: v1 + pad,
  };
}

/**
 * Poignées d'influence d'un segment en (temps, vitesse) : celle qui sort de `a` et celle qui
 * entre dans `b`. `null` si la courbe n'est pas une Bézier ou si la valeur ne change pas.
 */
export function speedHandles(
  seg: SpeedSegment,
): { out: [number, number]; in: [number, number] } | null {
  const i = influenceOf(seg.easing);
  if (!i || Math.abs(seg.rate) < 1e-9) return null;
  const span = seg.b - seg.a;
  return {
    out: [seg.a + i.outInfluence * span, seg.rate * i.outSlope],
    in: [seg.b - i.inInfluence * span, seg.rate * i.inSlope],
  };
}

/** Influence la plus courte : la poignée reste visible et attrapable. */
const MIN_INFLUENCE = 0.01;

/**
 * Nouvel easing quand on glisse une poignée d'influence jusqu'à (temps, vitesse) : la distance à
 * sa keyframe donne l'influence, la hauteur la vitesse. Mêmes bornes de courbe que l'éditeur
 * d'easing (dépassement compris), arrondi au millième comme `easingFromHandle`.
 */
export function easingFromSpeedHandle(
  seg: SpeedSegment,
  which: "out" | "in",
  time: number,
  speed: number,
): Easing {
  const current = influenceOf(seg.easing) ?? {
    outInfluence: 1 / 3,
    outSlope: 1,
    inInfluence: 1 / 3,
    inSlope: 1,
  };
  const span = Math.max(1, seg.b - seg.a);
  const reach = which === "out" ? (time - seg.a) / span : (seg.b - time) / span;
  const influence = Math.min(1, Math.max(MIN_INFLUENCE, reach));
  // Pente bornée pour que le point de contrôle reste dans [Y_MIN, Y_MAX] (comme l'éditeur).
  const rawSlope = seg.rate === 0 ? 1 : speed / seg.rate;
  const slope =
    which === "out"
      ? Math.min(Y_MAX / influence, Math.max(Y_MIN / influence, rawSlope))
      : Math.min((1 - Y_MIN) / influence, Math.max((1 - Y_MAX) / influence, rawSlope));
  const next =
    which === "out"
      ? { ...current, outInfluence: influence, outSlope: slope }
      : { ...current, inInfluence: influence, inSlope: slope };
  const easing = bezierFromInfluence(next);
  if (easing.type !== "bezier") return easing;
  const round = (v: number | null) => Math.round((v ?? 0) * 1000) / 1000;
  return {
    type: "bezier",
    x1: round(easing.x1),
    y1: round(easing.y1),
    x2: round(easing.x2),
    y2: round(easing.y2),
  };
}

// ---------------------------------------------------------------------------------------
// Vitesse continue (0.6) : « lisser » une keyframe, comme le « continuous bezier » d'AE
// ---------------------------------------------------------------------------------------

/**
 * Vitesse d'arrivée (`in`) ou de départ (`out`) d'un segment, en unités par seconde : la hauteur
 * de sa poignée d'influence (pente exacte de la Bézier à ce bout), sinon la pente mesurée.
 */
export function edgeSpeed(seg: SpeedSegment, which: "out" | "in"): number {
  const i = influenceOf(seg.easing);
  if (!i) return speedAt(seg, which === "out" ? seg.a : seg.b);
  return seg.rate * (which === "out" ? i.outSlope : i.inSlope);
}

/** Les deux segments autour de la keyframe à `time` (arrivée, départ), s'ils existent. */
export function aroundKey(
  segments: SpeedSegment[],
  time: number,
): { before: number; after: number } | null {
  const before = segments.findIndex((s) => s.b === time);
  const after = segments.findIndex((s) => s.a === time);
  return before >= 0 && after >= 0 ? { before, after } : null;
}

/** Vitesse continue à une keyframe : le changement total sur les deux segments par leur durée. */
function continuousSpeed(before: SpeedSegment, after: SpeedSegment): number {
  const change = before.rate * (before.b - before.a) + after.rate * (after.b - after.a);
  return change / Math.max(1, after.b - before.a);
}

/** Les deux côtés d'une keyframe ont-ils (presque) la même vitesse ? Poignées liées pendant un geste. */
export function isContinuous(before: SpeedSegment, after: SpeedSegment): boolean {
  if (!influenceOf(before.easing) || !influenceOf(after.easing)) return false;
  const a = edgeSpeed(before, "in");
  const b = edgeSpeed(after, "out");
  return Math.abs(a - b) <= 0.02 * Math.max(Math.abs(a), Math.abs(b), 1e-6);
}

/**
 * Easing d'un segment dont une poignée prend la vitesse `speed`, son influence gardée (même
 * calcul et mêmes bornes que le glisser d'une poignée). Une poignée sans longueur (linéaire)
 * prend un tiers du segment : sa pente se règle sans arrondi grossier.
 */
export function withEdgeSpeed(seg: SpeedSegment, which: "out" | "in", speed: number): Easing {
  const i = influenceOf(seg.easing);
  const own = which === "out" ? i?.outInfluence : i?.inInfluence;
  const influence = own !== undefined && own >= 0.05 ? own : 1 / 3;
  const span = seg.b - seg.a;
  const time = which === "out" ? seg.a + influence * span : seg.b - influence * span;
  return easingFromSpeedHandle(seg, which, time, speed);
}

/**
 * Lisse les keyframes à `times` : de part et d'autre, la même vitesse (moyenne des deux
 * segments), poignées alignées. Une keyframe de bout, ou entre deux segments sans Bézier
 * (maintien, ressort) ou immobiles, est laissée telle quelle. Renvoie les segments modifiés.
 */
export function smoothSegments(segments: SpeedSegment[], times: number[]): SpeedSegment[] {
  const next = segments.map((s) => ({ ...s }));
  for (const time of [...times].sort((a, b) => a - b)) {
    const around = aroundKey(next, time);
    const before = around ? next[around.before] : undefined;
    const after = around ? next[around.after] : undefined;
    if (!before || !after) continue;
    if (!influenceOf(before.easing) || !influenceOf(after.easing)) continue;
    if (Math.abs(before.rate) < 1e-9 || Math.abs(after.rate) < 1e-9) continue;
    const speed = continuousSpeed(before, after);
    before.easing = withEdgeSpeed(before, "in", speed);
    after.easing = withEdgeSpeed(after, "out", speed);
  }
  return next;
}

/** Commandes du lissage : un `SetKeyframeEasing` par segment changé (une transaction). */
export function smoothCommands(
  clip: Clip,
  prop: PropPath,
  segments: SpeedSegment[],
  times: number[],
): Command_Deserialize[] {
  const smoothed = smoothSegments(segments, times);
  return smoothed.flatMap((s, i) =>
    JSON.stringify(s.easing) === JSON.stringify(segments[i]?.easing)
      ? []
      : [
          {
            type: "SetKeyframeEasing" as const,
            keys: [{ clip: clip.id, prop, time: s.a }],
            easing: s.easing,
          },
        ],
  );
}
