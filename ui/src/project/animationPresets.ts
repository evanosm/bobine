import raw from "../../../presets/animations.json";
import type { Animatable, Clip, Command_Deserialize, Easing, Rational, Vec2 } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import { numberAt, type Point, vecAt } from "./motion";

/**
 * Préréglages d'animation (0.6) : entrées, sorties et emphases, en DONNÉES dans
 * `presets/animations.json` (racine du dépôt), le même fichier que lira le skill « motion design »
 * de Bob (lot E). Un préréglage n'est qu'une liste de keyframes relatives :
 * - `at` : part de la durée (0 = début de la fenêtre, 1 = fin) ;
 * - `value` : facteur de la valeur posée pour `opacity`, `scale` et `scale_xy`, degrés ajoutés
 *   pour `rotation`, décalage `{x, y}` en part du PETIT côté de la séquence pour `position` ;
 * - `easing` : la courbe du segment qui PART de cette keyframe (comme le modèle).
 * Une entrée occupe le début du clip, une sortie sa fin, une emphase est centrée sur la tête de
 * lecture (au milieu du clip si elle est dehors). Appliquer remplace l'animation déjà posée dans
 * la fenêtre, en une transaction. Testé dans `animationPresets.test.ts`.
 */

export type PresetKind = "entry" | "exit" | "emphasis";
export type PresetProp = "opacity" | "scale" | "position" | "rotation" | "scale_xy";

export type PresetKey = { prop: PresetProp; at: number; value: number | Point; easing: Easing };

export type AnimationPreset = {
  id: string;
  kind: PresetKind;
  /** Durée par défaut, en secondes. */
  duration: number;
  keys: PresetKey[];
};

const PROPS: PresetProp[] = ["opacity", "scale", "position", "rotation", "scale_xy"];
const VECTOR: ReadonlySet<PresetProp> = new Set(["position", "scale_xy"]);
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

function parseKey(v: unknown): PresetKey | null {
  if (!isRecord(v)) return null;
  const prop = PROPS.find((p) => p === v.prop);
  if (!prop || !finite(v.at) || v.at < 0 || v.at > 1) return null;
  const value = v.value;
  const easing = v.easing;
  if (!isRecord(easing) || typeof easing.type !== "string" || !EASINGS.has(easing.type))
    return null;
  if (VECTOR.has(prop)) {
    if (!isRecord(value) || !finite(value.x) || !finite(value.y)) return null;
    return { prop, at: v.at, value: { x: value.x, y: value.y }, easing: easing as Easing };
  }
  if (!finite(value)) return null;
  return { prop, at: v.at, value, easing: easing as Easing };
}

/** Les préréglages valides du fichier (un préréglage mal formé est écarté). */
export function parsePresets(data: unknown): AnimationPreset[] {
  if (!isRecord(data) || data.version !== 1 || !Array.isArray(data.presets)) return [];
  const out: AnimationPreset[] = [];
  for (const p of data.presets) {
    if (!isRecord(p) || typeof p.id !== "string" || !finite(p.duration) || p.duration <= 0)
      continue;
    if (p.kind !== "entry" && p.kind !== "exit" && p.kind !== "emphasis") continue;
    if (!Array.isArray(p.keys)) continue;
    const keys = p.keys.map(parseKey);
    if (keys.length === 0 || keys.some((k) => k === null)) continue;
    out.push({ id: p.id, kind: p.kind, duration: p.duration, keys: keys as PresetKey[] });
  }
  return out;
}

export const ANIMATION_PRESETS: AnimationPreset[] = parsePresets(raw);

export function presetsOf(kind: PresetKind): AnimationPreset[] {
  return ANIMATION_PRESETS.filter((p) => p.kind === kind);
}

export function presetById(id: string): AnimationPreset | undefined {
  return ANIMATION_PRESETS.find((p) => p.id === id);
}

/** Fenêtre (flicks relatifs au clip) qu'occupe le préréglage. `playhead` : relatif au clip. */
export function presetWindow(
  clip: Clip,
  preset: AnimationPreset,
  seconds: number = preset.duration,
  playhead: number | null = null,
): { from: number; to: number } {
  const length = Math.min(Math.round(seconds * FLICKS_PER_SECOND), clip.duration);
  if (preset.kind === "entry") return { from: 0, to: length };
  if (preset.kind === "exit") return { from: clip.duration - length, to: clip.duration };
  const inside = playhead !== null && playhead >= 0 && playhead <= clip.duration;
  const center = inside ? playhead : clip.duration / 2;
  const from = Math.min(Math.max(0, center - length / 2), clip.duration - length);
  return { from, to: from + length };
}

type AnyAnim = Animatable<number | null> | Animatable<Vec2>;

function animOfProp(clip: Clip, prop: PresetProp): AnyAnim | null {
  const t = clip.props.transform;
  switch (prop) {
    case "opacity":
      return clip.props.opacity;
    case "scale":
      return t.scale;
    case "position":
      return t.position;
    case "rotation":
      return t.rotation;
    case "scale_xy":
      return t.scale_xy ?? { type: "static", value: { x: 1, y: 1 } };
  }
}

/** Sans les keyframes de la fenêtre ; si rien ne reste, la valeur posée vient de la fenêtre. */
function cleaned(anim: AnyAnim, from: number, to: number, kind: PresetKind): AnyAnim {
  if (anim.type !== "keyframed") return anim;
  const inWindow = (time: number) => time >= from && time <= to;
  const kept = anim.value.filter((k) => !inWindow(k.time));
  if (kept.length > 0) return { ...anim, value: kept } as AnyAnim;
  const removed = anim.value.filter((k) => inWindow(k.time));
  // Une entrée finit sur la valeur posée, une sortie ou une emphase en part.
  const rest = kind === "entry" ? removed.at(-1) : removed[0];
  return rest ? ({ type: "static", value: rest.value } as AnyAnim) : anim;
}

export type PresetOptions = {
  /** Durée voulue (secondes), sinon celle du préréglage. */
  duration?: number;
  /** Tête de lecture relative au clip (flicks), pour une emphase. */
  playhead?: number | null;
};

/**
 * Commandes d'un préréglage sur un clip : retire les keyframes déjà posées dans la fenêtre sur les
 * propriétés de mouvement, puis pose les siennes, alignées sur les images de la séquence.
 */
export function presetCommands(
  clip: Clip,
  preset: AnimationPreset,
  sequence: { width: number; height: number; fps: Rational },
  options: PresetOptions = {},
): Command_Deserialize[] {
  const { from, to } = presetWindow(clip, preset, options.duration, options.playhead ?? null);
  const frame = Math.round((FLICKS_PER_SECOND * sequence.fps.den) / sequence.fps.num);
  const snap = (t: number) => Math.min(clip.duration, Math.max(0, Math.round(t / frame) * frame));
  const unit = Math.min(sequence.width, sequence.height);
  const commands: Command_Deserialize[] = [];
  for (const prop of PROPS) {
    const anim = animOfProp(clip, prop);
    if (anim?.type !== "keyframed") continue;
    for (const k of anim.value)
      if (k.time >= from && k.time <= to)
        commands.push({ type: "RemoveKeyframe", clip: clip.id, prop, time: k.time });
  }
  // Valeur posée : celle qui reste une fois la fenêtre vidée, lue au bord côté clip.
  const restAt = preset.kind === "entry" ? to : from;
  const rest = (prop: PresetProp) => {
    const anim = animOfProp(clip, prop);
    return anim ? cleaned(anim, from, to, preset.kind) : null;
  };
  // Une seule keyframe par instant et par propriété (deux `at` qui tombent sur la même image).
  const seen = new Set<string>();
  for (const key of preset.keys) {
    const time = snap(from + (to - from) * key.at);
    const id = `${key.prop}@${time}`;
    if (seen.has(id)) continue;
    seen.add(id);
    const base = rest(key.prop);
    let value: number | Vec2;
    if (key.prop === "position") {
      const p = base ? vecAt(base as Animatable<Vec2>, restAt) : { x: 0, y: 0 };
      const v = key.value as Point;
      value = { x: Math.round(p.x + v.x * unit), y: Math.round(p.y + v.y * unit) };
    } else if (key.prop === "scale_xy") {
      const p = base ? vecAt(base as Animatable<Vec2>, restAt) : { x: 1, y: 1 };
      const v = key.value as Point;
      value = { x: p.x * v.x, y: p.y * v.y };
    } else {
      const fallback = key.prop === "rotation" ? 0 : 1;
      const p = base ? numberAt(base as Animatable<number | null>, restAt) : fallback;
      const v = key.value as number;
      value = key.prop === "rotation" ? p + v : p * v;
      if (key.prop === "opacity") value = Math.min(1, Math.max(0, value));
    }
    commands.push({
      type: "SetKeyframe",
      clip: clip.id,
      prop: key.prop,
      time,
      value,
      easing: key.easing,
    });
  }
  return commands;
}
