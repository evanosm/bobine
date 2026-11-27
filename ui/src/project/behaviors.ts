import type { Animatable, Behavior, BehaviorKind, Clip, Command_Deserialize } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import { numberAt, vecAt } from "./motion";

/**
 * Comportements (0.6) : miroir EXACT de `crates/core/src/behaviors.rs::motion_at`. L'overlay du
 * viewer ajoute ce mouvement au transform propre du clip, avant ses parents, comme le rendu
 * (`playback::layer_for`). Même formule, mêmes valeurs de référence dans les deux tests
 * (`behaviors.test.ts`, `behaviors_give_the_reference_values_shared_with_the_viewer_overlay`).
 */

export type BehaviorParam = { key: string; min: number; max: number; default: number };

const param = (key: string, min: number, max: number, def: number): BehaviorParam => ({
  key,
  min,
  max,
  default: def,
});

/** Paramètres de chaque comportement : clé, bornes, défaut (tables de `behaviors.rs`). */
export const BEHAVIOR_PARAMS: Record<BehaviorKind, BehaviorParam[]> = {
  spin: [param("speed", -3600, 3600, 90)],
  float: [
    param("amplitude", 0, 2000, 12),
    param("period", 0.1, 60, 3),
    param("rotation", 0, 180, 0),
  ],
  wiggle: [
    param("amplitude", 0, 2000, 20),
    param("frequency", 0.1, 30, 2),
    param("rotation", 0, 180, 0),
    param("scale", 0, 100, 0),
  ],
  overshoot: [
    param("amount", 0, 1, 0.5),
    param("frequency", 0.5, 10, 3),
    param("decay", 0.5, 20, 6),
  ],
};

export const BEHAVIOR_KINDS: BehaviorKind[] = ["spin", "float", "wiggle", "overshoot"];

/** Comportements d'un clip, au plus (`MAX_BEHAVIORS_PER_CLIP`). */
export const MAX_BEHAVIORS = 8;

export type BehaviorMotion = { dx: number; dy: number; rotation: number; scale: number };

export const NO_MOTION: BehaviorMotion = { dx: 0, dy: 0, rotation: 0, scale: 1 };

/** Valeur d'un paramètre à `local` (son défaut s'il manque). */
export function paramAt(behavior: Behavior, key: string, local: number): number {
  const anim = behavior.params?.[key];
  if (anim) return numberAt(anim, local);
  return BEHAVIOR_PARAMS[behavior.kind].find((p) => p.key === key)?.default ?? 0;
}

const MASK64 = (1n << 64n) - 1n;
const mul64 = (a: bigint, b: bigint) => (a * b) & MASK64;

/** Nombre pseudo-aléatoire dans [-1, 1] pour (graine, canal, case) : splitmix64, comme Rust. */
function noiseAt(seed: number, channel: number, cell: number): number {
  let x =
    ((BigInt(seed >>> 0) << 32n) | BigInt(channel >>> 0)) ^
    mul64(BigInt.asUintN(64, BigInt(cell)), 0x9e3779b97f4a7c15n);
  x = mul64(x ^ (x >> 30n), 0xbf58476d1ce4e5b9n);
  x = mul64(x ^ (x >> 27n), 0x94d049bb133111ebn);
  x ^= x >> 31n;
  return (Number(x >> 11n) / 2 ** 53) * 2 - 1;
}

/** Bruit lisse : valeurs aléatoires aux entiers, raccord en cosinus entre deux. */
function smoothNoise(seed: number, channel: number, x: number): number {
  const cell = Math.floor(x);
  const t = x - cell;
  const a = noiseAt(seed, channel, cell);
  const b = noiseAt(seed, channel, cell + 1);
  const s = (1 - Math.cos(t * Math.PI)) / 2;
  return a + (b - a) * s;
}

const seconds = (t: number) => t / FLICKS_PER_SECOND;

/**
 * Dépassement d'une animation qui arrive sur une keyframe tenue : oscillation amortie,
 * proportionnelle à la vitesse d'arrivée.
 */
function overshoot<T>(
  anim: Animatable<T>,
  local: number,
  spring: [number, number, number],
  valueAt: (t: number) => number,
  same: (a: T, b: T) => boolean,
): number {
  if (anim.type !== "keyframed") return 0;
  const keys = anim.value;
  let k = -1;
  for (let i = keys.length - 1; i >= 0; i--) {
    if ((keys[i]?.time ?? Infinity) <= local) {
      k = i;
      break;
    }
  }
  const key = keys[k];
  const previous = keys[k - 1];
  if (k <= 0 || !key || !previous) return 0;
  const next = keys[k + 1];
  if (next && !same(next.value, key.value)) return 0;
  const landing = key.time;
  const h = Math.min(Math.trunc(FLICKS_PER_SECOND / 120), landing - previous.time);
  if (h <= 0) return 0;
  const velocity = (valueAt(landing) - valueAt(landing - h)) / seconds(h);
  const dt = seconds(local - landing);
  const [amount, frequency, decay] = spring;
  const omega = 2 * Math.PI * frequency;
  return ((amount * velocity * Math.sin(omega * dt)) / omega) * Math.exp(-decay * dt);
}

type Xy = { x: number | null; y: number | null };
const sameXy = (a: Xy, b: Xy) => a.x === b.x && a.y === b.y;
const sameNumber = (a: number | null, b: number | null) => a === b;

/** Mouvement ajouté par les comportements actifs d'un clip à `local` (flicks relatifs au clip). */
export function behaviorMotionAt(clip: Clip, local: number): BehaviorMotion {
  const behaviors = clip.props.behaviors ?? [];
  if (behaviors.length === 0) return NO_MOTION;
  const m = { ...NO_MOTION };
  const t = seconds(local);
  const transform = clip.props.transform;
  for (const b of behaviors) {
    if (!b.enabled) continue;
    const p = (key: string) => paramAt(b, key, local);
    switch (b.kind) {
      case "spin":
        m.rotation += p("speed") * t;
        break;
      case "float": {
        const phase = (noiseAt(b.seed, 9, 0) + 1) * Math.PI;
        const angle = (2 * Math.PI * t) / p("period") + phase;
        m.dy += p("amplitude") * Math.sin(angle);
        m.rotation += p("rotation") * Math.sin(angle / 2);
        break;
      }
      case "wiggle": {
        const x = t * p("frequency");
        m.dx += p("amplitude") * smoothNoise(b.seed, 0, x);
        m.dy += p("amplitude") * smoothNoise(b.seed, 1, x);
        m.rotation += p("rotation") * smoothNoise(b.seed, 2, x);
        m.scale *= 1 + (p("scale") / 100) * smoothNoise(b.seed, 3, x);
        break;
      }
      case "overshoot": {
        const spring: [number, number, number] = [p("amount"), p("frequency"), p("decay")];
        const pos = transform.position;
        m.dx += overshoot(pos, local, spring, (at) => vecAt(pos, at).x, sameXy);
        m.dy += overshoot(pos, local, spring, (at) => vecAt(pos, at).y, sameXy);
        const rot = transform.rotation;
        m.rotation += overshoot(rot, local, spring, (at) => numberAt(rot, at), sameNumber);
        const sc = transform.scale;
        m.scale *= 1 + overshoot(sc, local, spring, (at) => numberAt(sc, at), sameNumber);
        break;
      }
    }
  }
  return m;
}

/** Graine stable tirée de l'id (FNV-1a), comme `behaviors::seed_from_id`. */
export function seedFromId(id: string): number {
  let hash = 0x811c9dc5;
  for (const byte of new TextEncoder().encode(id)) {
    hash = Math.imul(hash ^ byte, 0x01000193) >>> 0;
  }
  return hash >>> 0;
}

/** Ajouter un comportement à des clips (valeurs par défaut, réglables ensuite). */
export function addBehaviorCommand(
  clips: string[],
  kind: BehaviorKind,
  id: string,
): Command_Deserialize {
  return { type: "AddBehavior", clips, behavior: id, kind, params: {} };
}
