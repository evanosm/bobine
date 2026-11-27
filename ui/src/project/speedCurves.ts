import type { Clip, Easing, Keyframe, SpeedPreset } from "../bindings";
import { ease } from "./easings";

/**
 * Courbes de vitesse (E1) : préréglages posés d'un clic et tracé de leurs vignettes. Les
 * formes sont celles de `SpeedPreset::shape` en Rust (le moteur calcule la vraie courbe et la
 * durée du clip) : position dans le clip en millièmes, vitesse.
 */
export const SPEED_PRESETS: { id: SpeedPreset; shape: [number, number][] }[] = [
  {
    id: "ramp_up",
    shape: [
      [0, 0.4],
      [1000, 2.5],
    ],
  },
  {
    id: "ramp_down",
    shape: [
      [0, 2.5],
      [1000, 0.4],
    ],
  },
  {
    id: "impact",
    shape: [
      [0, 3],
      [400, 0.3],
      [600, 0.3],
      [1000, 3],
    ],
  },
  {
    id: "slow_middle",
    shape: [
      [0, 1],
      [350, 0.3],
      [650, 0.3],
      [1000, 1],
    ],
  },
];

/** Courbe des préréglages : douce entre deux points, comme en Rust. */
const PRESET_EASING: Easing = { type: "ease_in_out" };

/** Plus petite et plus grande vitesse d'une courbe. */
export const MIN_SPEED = 0.1;
export const MAX_SPEED = 10;

/**
 * Hauteur d'une vitesse dans un tracé, de 0 (10 %) à 1 (1 000 %), en échelle logarithmique :
 * 100 % au milieu, 50 % et 200 % à égale distance (comme les éditeurs de vitesse).
 */
export function speedHeight(rate: number): number {
  const r = Math.min(MAX_SPEED, Math.max(MIN_SPEED, rate));
  return (Math.log10(r) + 1) / 2;
}

/** Inverse de `speedHeight`. */
export function speedFromHeight(h: number): number {
  const v = 10 ** (Math.min(1, Math.max(0, h)) * 2 - 1);
  return Math.min(MAX_SPEED, Math.max(MIN_SPEED, v));
}

/** Points (position 0 à 1, vitesse) d'une suite de keyframes de vitesse, échantillonnés. */
export function sampleSpeed(
  keys: { time: number; value: number; easing: Easing }[],
  perSegment = 24,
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
      points.push([
        a.time + (b.time - a.time) * p,
        a.value + (b.value - a.value) * ease(a.easing, p),
      ]);
    }
  });
  return points;
}

/** Les keyframes d'un préréglage, en position 0 à 1. */
export function presetKeys(id: SpeedPreset): { time: number; value: number; easing: Easing }[] {
  const preset = SPEED_PRESETS.find((p) => p.id === id);
  return (preset?.shape ?? []).map(([permille, value]) => ({
    time: permille / 1000,
    value,
    easing: PRESET_EASING,
  }));
}

/** Tracé SVG d'une courbe de vitesse dans un cadre `w` × `h` (marge `pad`), temps de 0 à 1. */
export function speedPath(
  keys: { time: number; value: number; easing: Easing }[],
  w: number,
  h: number,
  pad: number,
): string {
  return sampleSpeed(keys)
    .map(([t, v], i) => {
      const x = pad + t * (w - 2 * pad);
      const y = pad + (1 - speedHeight(v)) * (h - 2 * pad);
      return `${i === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
}

/** Tracé d'un arrêt sur image : normal, figé (vitesse nulle, en bas), normal. */
export function freezePath(w: number, h: number, pad: number): string {
  const mid = pad + (1 - speedHeight(1)) * (h - 2 * pad);
  const floor = h - pad;
  const x = (t: number) => (pad + t * (w - 2 * pad)).toFixed(1);
  return `M${x(0)},${mid} L${x(0.35)},${mid} L${x(0.35)},${floor} L${x(0.65)},${floor} L${x(0.65)},${mid} L${x(1)},${mid}`;
}

/** Le préréglage qui a posé cette courbe, s'il se reconnaît (même nombre de points, mêmes vitesses). */
export function presetOf(clip: Clip): SpeedPreset | null {
  const speed = clip.props.speed;
  if (speed?.type !== "curve") return null;
  const values = speed.keyframes.map((k: Keyframe<number | null>) => k.value ?? 1);
  const found = SPEED_PRESETS.find(
    (p) =>
      p.shape.length === values.length &&
      p.shape.every(([, v], i) => Math.abs(v - (values[i] ?? 0)) < 1e-3),
  );
  return found?.id ?? null;
}
