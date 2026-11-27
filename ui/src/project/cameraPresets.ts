import raw from "../../../presets/camera.json";
import type { Clip, Command_Deserialize, Easing, Rational, Vec2 } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import { numberAt, type Point, vecAt } from "./motion";

/**
 * Préréglages de caméra (0.6-C), en DONNÉES dans `presets/camera.json` (racine du dépôt, à côté
 * des préréglages d'animation du lot B), le fichier que lira Bob (lot E). Un préréglage n'écrit
 * que des keyframes ordinaires sur le clip caméra, en une transaction :
 * - `window` : `clip` (tout le clip) ou `playhead` (à la tête de lecture, `duration` secondes,
 *   reculé pour tenir dans le clip) ;
 * - `keys` : `at` = part de la fenêtre (0 à 1) ; `value` = facteur du zoom de départ pour
 *   `scale`, décalage `{x, y}` en part du PETIT côté de la séquence pour `position` (point
 *   regardé), degrés ajoutés pour `rotation` ; `easing` = courbe du segment qui PART de la clé ;
 * - `noise` (secousse, caméra à main) : une clé toutes les `1/rate` s, tirée d'un générateur à
 *   GRAINE FIXE (`seed`) : même préréglage, même mouvement, à l'aperçu comme à l'export.
 *   `position` (part du petit côté) et `rotation` (degrés) sont les amplitudes ; `decay` les
 *   éteint au long de la fenêtre. Première et dernière clés = valeur de départ.
 * Appliquer remplace, pour les propriétés touchées, les keyframes déjà posées dans la fenêtre.
 */

export type CameraProp = "position" | "scale" | "rotation";
export type CameraPresetKey = {
  prop: CameraProp;
  at: number;
  value: number | Point;
  easing: Easing;
};
export type CameraNoise = {
  seed: number;
  rate: number;
  position: number;
  rotation: number;
  decay: boolean;
};
export type CameraPreset = {
  id: string;
  window: "clip" | "playhead";
  /** Secondes, pour une fenêtre à la tête de lecture. */
  duration: number;
  keys: CameraPresetKey[];
  noise: CameraNoise | null;
};

/** Plafond de clés par propriété (caméra à main sur un long clip). */
export const MAX_NOISE_KEYS = 600;

const EASINGS = new Set([
  "linear",
  "hold",
  "ease_in",
  "ease_out",
  "ease_in_out",
  "bezier",
  "spring",
]);
const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null;
const finite = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);

function parseKey(v: unknown): CameraPresetKey | null {
  if (!isRecord(v) || !finite(v.at) || v.at < 0 || v.at > 1) return null;
  const prop = (["position", "scale", "rotation"] as const).find((p) => p === v.prop);
  const easing = v.easing;
  if (!prop || !isRecord(easing) || typeof easing.type !== "string" || !EASINGS.has(easing.type))
    return null;
  const value = v.value;
  if (prop === "position") {
    if (!isRecord(value) || !finite(value.x) || !finite(value.y)) return null;
    return { prop, at: v.at, value: { x: value.x, y: value.y }, easing: easing as Easing };
  }
  if (!finite(value)) return null;
  return { prop, at: v.at, value, easing: easing as Easing };
}

function parseNoise(v: unknown): CameraNoise | null {
  if (!isRecord(v)) return null;
  const { seed, rate, position, rotation, decay } = v;
  if (!finite(seed) || !finite(rate) || rate <= 0 || rate > 60) return null;
  if (!finite(position) || !finite(rotation) || typeof decay !== "boolean") return null;
  return { seed, rate, position, rotation, decay };
}

/** Les préréglages valides du fichier (un préréglage mal formé est écarté). */
export function parseCameraPresets(data: unknown): CameraPreset[] {
  if (!isRecord(data) || data.version !== 1 || !Array.isArray(data.presets)) return [];
  const out: CameraPreset[] = [];
  for (const p of data.presets) {
    if (!isRecord(p) || typeof p.id !== "string") continue;
    if (p.window !== "clip" && p.window !== "playhead") continue;
    const duration = finite(p.duration) && p.duration > 0 ? p.duration : 0;
    if (p.window === "playhead" && duration === 0) continue;
    const keys = Array.isArray(p.keys) ? p.keys.map(parseKey) : [];
    if (keys.some((k) => k === null)) continue;
    const noise = p.noise === undefined ? null : parseNoise(p.noise);
    if (p.noise !== undefined && !noise) continue;
    if (keys.length === 0 && !noise) continue;
    out.push({ id: p.id, window: p.window, duration, keys: keys as CameraPresetKey[], noise });
  }
  return out;
}

export const CAMERA_PRESETS: CameraPreset[] = parseCameraPresets(raw);

/** Générateur à graine fixe (mulberry32) : nombres dans [0, 1). */
export function seeded(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Fenêtre du préréglage dans le clip, en flicks relatifs à son début, bornée aux images. */
export function presetWindow(
  preset: CameraPreset,
  clip: Clip,
  playhead: number,
  fps: Rational,
): { start: number; end: number } {
  const frame = (FLICKS_PER_SECOND * fps.den) / fps.num;
  const snap = (t: number) => Math.round(Math.round(t / frame) * frame);
  if (preset.window === "clip") return { start: 0, end: snap(clip.duration - frame) };
  const length = Math.min(snap(preset.duration * FLICKS_PER_SECOND), clip.duration);
  const local = Math.min(Math.max(0, playhead - clip.timeline_start), clip.duration);
  const start = Math.max(0, Math.min(snap(local), snap(clip.duration - frame) - length));
  return { start, end: Math.min(start + length, snap(clip.duration - frame)) };
}

type Key = { prop: CameraProp; time: number; value: number | Point; easing: Easing };

/** Clés absolues (flicks relatifs au clip) d'un préréglage. */
export function presetKeys(
  preset: CameraPreset,
  clip: Clip,
  window: { start: number; end: number },
  shortSide: number,
  fps: Rational,
): Key[] {
  const t = clip.props.transform;
  const base = {
    position: vecAt(t.position, window.start),
    scale: numberAt(t.scale, window.start),
    rotation: numberAt(t.rotation, window.start),
  };
  const frame = (FLICKS_PER_SECOND * fps.den) / fps.num;
  const span = window.end - window.start;
  const timeAt = (at: number) => window.start + Math.round(Math.round((span * at) / frame) * frame);
  const keys: Key[] = preset.keys.map((k) => ({
    prop: k.prop,
    time: timeAt(k.at),
    easing: k.easing,
    value: presetValue(k.prop, k.value, base, shortSide),
  }));
  if (preset.noise) keys.push(...noiseKeys(preset.noise, base, window, shortSide, frame));
  // Une clé par instant et par propriété : la dernière gagne (deux `at` tombés sur la même image).
  const unique = new Map(keys.map((k) => [`${k.prop}:${k.time}`, k]));
  return [...unique.values()].sort((a, b) => a.time - b.time);
}

type Base = { position: Point; scale: number; rotation: number };

function presetValue(prop: CameraProp, value: number | Point, base: Base, shortSide: number) {
  if (prop === "position" && typeof value === "object")
    return {
      x: Math.round(base.position.x + value.x * shortSide),
      y: Math.round(base.position.y + value.y * shortSide),
    };
  const n = typeof value === "number" ? value : 0;
  if (prop === "scale") return Number((base.scale * n).toFixed(4));
  return Number((base.rotation + n).toFixed(2));
}

function noiseKeys(
  noise: CameraNoise,
  base: Base,
  window: { start: number; end: number },
  shortSide: number,
  frame: number,
): Key[] {
  const random = seeded(noise.seed);
  const span = window.end - window.start;
  const step = Math.max(frame, Math.round(FLICKS_PER_SECOND / noise.rate / frame) * frame);
  const count = Math.min(MAX_NOISE_KEYS, Math.max(1, Math.round(span / step)));
  const easing: Easing = { type: "ease_in_out" };
  const keys: Key[] = [];
  for (let i = 0; i <= count; i++) {
    const time =
      i === count ? window.end : window.start + Math.round((span * i) / count / frame) * frame;
    const k = i / count;
    const amount = i === 0 || i === count ? 0 : noise.decay ? (1 - k) ** 2 : 1;
    const dx = (random() * 2 - 1) * noise.position * shortSide * amount;
    const dy = (random() * 2 - 1) * noise.position * shortSide * amount;
    const dr = (random() * 2 - 1) * noise.rotation * amount;
    if (noise.position > 0)
      keys.push({
        prop: "position",
        time,
        easing,
        value: { x: Math.round(base.position.x + dx), y: Math.round(base.position.y + dy) },
      });
    if (noise.rotation > 0)
      keys.push({ prop: "rotation", time, easing, value: Number((base.rotation + dr).toFixed(2)) });
  }
  return keys;
}

/**
 * Commandes d'un préréglage sur un clip caméra : les keyframes déjà posées dans la fenêtre pour
 * les propriétés touchées partent, puis les nouvelles sont posées (une transaction).
 */
export function cameraPresetCommands(
  preset: CameraPreset,
  clip: Clip,
  playhead: number,
  sequence: { width: number; height: number; fps: Rational },
): Command_Deserialize[] {
  const window = presetWindow(preset, clip, playhead, sequence.fps);
  const keys = presetKeys(
    preset,
    clip,
    window,
    Math.min(sequence.width, sequence.height),
    sequence.fps,
  );
  const touched = new Set(keys.map((k) => k.prop));
  const commands: Command_Deserialize[] = [];
  const t = clip.props.transform;
  for (const prop of touched) {
    const anim = t[prop];
    if (anim.type !== "keyframed") continue;
    for (const key of anim.value)
      if (key.time >= window.start && key.time <= window.end)
        commands.push({ type: "RemoveKeyframe", clip: clip.id, prop, time: key.time });
  }
  for (const k of keys)
    commands.push({
      type: "SetKeyframe",
      clip: clip.id,
      prop: k.prop,
      time: k.time,
      value: k.value as number | Vec2,
      easing: k.easing,
    });
  return commands;
}
