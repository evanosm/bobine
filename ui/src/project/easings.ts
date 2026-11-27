import { commands, type Easing, type PropPath } from "../bindings";
import { createStore } from "../lib/store";
import { pref } from "../settings/prefs";

/**
 * Easings (knowledge/12, V5) : préréglages en vignettes, intensité, courbes et ressorts.
 *
 * `ease` est le portage EXACT de `crates/core/src/animation.rs` : la bille des vignettes et
 * l'aperçu de l'éditeur de courbe montrent ce que l'export rendra (mêmes valeurs testées des
 * deux côtés).
 */

export type Bezier = { x1: number; y1: number; x2: number; y2: number };

const bezier = (x1: number, y1: number, x2: number, y2: number): Easing => ({
  type: "bezier",
  x1,
  y1,
  x2,
  y2,
});

/** Les courbes CSS du modèle, en points de contrôle (éditeur de courbe, intensité). */
const NAMED_BEZIERS: Partial<Record<Easing["type"], Bezier>> = {
  linear: { x1: 0, y1: 0, x2: 1, y2: 1 },
  ease_in: { x1: 0.42, y1: 0, x2: 1, y2: 1 },
  ease_out: { x1: 0, y1: 0, x2: 0.58, y2: 1 },
  ease_in_out: { x1: 0.42, y1: 0, x2: 0.58, y2: 1 },
};

export type EasingPreset = {
  /** Clé de `easings.names.*`. */
  id: string;
  easing: Easing;
};

/** Les 8 vignettes du popover, dans l'ordre du brief. */
export const MAIN_PRESETS: EasingPreset[] = [
  { id: "linear", easing: { type: "linear" } },
  { id: "smooth", easing: { type: "ease_in_out" } },
  { id: "slowStart", easing: { type: "ease_in" } },
  { id: "brake", easing: { type: "ease_out" } },
  { id: "fastStop", easing: bezier(0.16, 1, 0.3, 1) },
  { id: "overshoot", easing: bezier(0.34, 1.56, 0.64, 1) },
  { id: "anticipation", easing: bezier(0.36, 0, 0.66, -0.56) },
  { id: "hold", easing: { type: "hold" } },
];

/** « Plus… » : courbes d'easings.net (recontrôlées), Material et ressorts. */
export const MORE_PRESETS: EasingPreset[] = [
  { id: "sineIn", easing: bezier(0.12, 0, 0.39, 0) },
  { id: "sineOut", easing: bezier(0.61, 1, 0.88, 1) },
  { id: "sineInOut", easing: bezier(0.37, 0, 0.63, 1) },
  { id: "quadIn", easing: bezier(0.11, 0, 0.5, 0) },
  { id: "quadOut", easing: bezier(0.5, 1, 0.89, 1) },
  { id: "quadInOut", easing: bezier(0.45, 0, 0.55, 1) },
  { id: "cubicIn", easing: bezier(0.32, 0, 0.67, 0) },
  { id: "cubicOut", easing: bezier(0.33, 1, 0.68, 1) },
  { id: "cubicInOut", easing: bezier(0.65, 0, 0.35, 1) },
  { id: "quartIn", easing: bezier(0.5, 0, 0.75, 0) },
  { id: "quartOut", easing: bezier(0.25, 1, 0.5, 1) },
  { id: "quartInOut", easing: bezier(0.76, 0, 0.24, 1) },
  { id: "quintIn", easing: bezier(0.64, 0, 0.78, 0) },
  { id: "quintOut", easing: bezier(0.22, 1, 0.36, 1) },
  { id: "quintInOut", easing: bezier(0.83, 0, 0.17, 1) },
  { id: "expoIn", easing: bezier(0.7, 0, 0.84, 0) },
  { id: "expoInOut", easing: bezier(0.87, 0, 0.13, 1) },
  { id: "backInOut", easing: bezier(0.68, -0.6, 0.32, 1.6) },
  { id: "material", easing: bezier(0.2, 0, 0, 1) },
  { id: "springGentle", easing: { type: "spring", bounce: 0.15 } },
  { id: "springBouncy", easing: { type: "spring", bounce: 0.4 } },
  { id: "springElastic", easing: { type: "spring", bounce: 0.8 } },
];

export const ALL_PRESETS: EasingPreset[] = [...MAIN_PRESETS, ...MORE_PRESETS];

const pick = (ids: string[]) => MAIN_PRESETS.filter((p) => ids.includes(p.id));

/** Vignettes d'une transition (US-3.8) : quelques courbes, sans dépassement (un fondu ne dépasse pas). */
export const TRANSITION_PRESETS: EasingPreset[] = pick(["linear", "smooth", "brake", "fastStop"]);

/** Vignettes d'un animateur de texte (US-8.2) : du caractère, dépassement compris. */
export const TEXT_ANIMATOR_PRESETS: EasingPreset[] = pick([
  "linear",
  "smooth",
  "slowStart",
  "brake",
  "fastStop",
  "overshoot",
]);

// ---------------------------------------------------------------------------------------
// Évaluation (même calcul que le cœur Rust)
// ---------------------------------------------------------------------------------------

/** Progression easée dans [0, 1] (peut dépasser pour un dépassement ou un ressort). */
export function ease(easing: Easing, t: number): number {
  const x = Math.min(1, Math.max(0, t));
  switch (easing.type) {
    case "linear":
      return x;
    case "hold":
      return 0;
    case "spring":
      return spring(easing.bounce ?? 0, x);
    case "bezier":
      return cubicBezier(asBezier(easing) ?? { x1: 0, y1: 0, x2: 1, y2: 1 }, x);
    default: {
      const named = NAMED_BEZIERS[easing.type];
      return named ? cubicBezier(named, x) : x;
    }
  }
}

function cubicBezier(b: Bezier, t: number): number {
  const curve = (p1: number, p2: number, s: number) => {
    const inv = 1 - s;
    return 3 * inv * inv * s * p1 + 3 * inv * s * s * p2 + s * s * s;
  };
  let low = 0;
  let high = 1;
  for (let i = 0; i < 30; i++) {
    const mid = (low + high) / 2;
    if (curve(b.x1, b.x2, mid) < t) low = mid;
    else high = mid;
  }
  return curve(b.y1, b.y2, (low + high) / 2);
}

/** Ressort amorti qui se pose exactement sur 1 (voir `spring` dans `animation.rs`). */
export function spring(bounce: number, t: number): number {
  const x = Math.min(1, Math.max(0, t));
  const damping = 1 - 0.9 * Math.min(1, Math.max(0, bounce));
  const omega = Math.max(5 / damping, 14);
  let deviation: number;
  if (damping >= 1) {
    deviation = Math.exp(-omega * x) * (1 + omega * x);
  } else {
    const damped = omega * Math.sqrt(1 - damping * damping);
    deviation =
      Math.exp(-damping * omega * x) *
      (Math.cos(damped * x) + ((damping * omega) / damped) * Math.sin(damped * x));
  }
  return 1 - deviation * (1 - x ** 4);
}

/**
 * Pente de la courbe à la progression `t` : vitesse relative (1 = celle d'un mouvement linéaire
 * sur le même segment). Même calcul que `ease_slope` (`animation.rs`), valeurs testées des deux
 * côtés : le graphe de vitesse montre ce que l'export rendra.
 */
export function easeSlope(easing: Easing, t: number): number {
  if (easing.type === "hold") return 0;
  const h = 1e-3;
  const a = Math.max(0, t - h);
  const b = Math.min(1, t + h);
  return (ease(easing, b) - ease(easing, a)) / (b - a);
}

/**
 * Poignées d'influence d'une Bézier (graphe de vitesse, façon After Effects) : part du segment
 * couverte par chaque poignée (0 à 1) et pente relative au départ et à l'arrivée.
 */
export type Influence = {
  outInfluence: number;
  outSlope: number;
  inInfluence: number;
  inSlope: number;
};

/** Même calcul qu'`influence_of` (`animation.rs`) ; `null` pour le maintien et le ressort. */
export function influenceOf(easing: Easing): Influence | null {
  const b = asBezier(easing);
  if (!b) return null;
  return {
    outInfluence: b.x1,
    outSlope: b.x1 > 1e-4 ? b.y1 / b.x1 : easeSlope(easing, 0),
    inInfluence: 1 - b.x2,
    inSlope: 1 - b.x2 > 1e-4 ? (1 - b.y2) / (1 - b.x2) : easeSlope(easing, 1),
  };
}

/** Inverse d'`influenceOf` (même calcul que `bezier_from_influence`) : toujours valide. */
export function bezierFromInfluence(i: Influence): Easing {
  const out = Math.min(1, Math.max(0, i.outInfluence));
  const inn = Math.min(1, Math.max(0, i.inInfluence));
  return bezier(out, i.outSlope * out, 1 - inn, 1 - i.inSlope * inn);
}

/** Points de contrôle de l'easing, ou `null` (maintien, ressort : pas de courbe de Bézier). */
export function asBezier(easing: Easing): Bezier | null {
  if (easing.type === "bezier")
    return { x1: easing.x1 ?? 0, y1: easing.y1 ?? 0, x2: easing.x2 ?? 1, y2: easing.y2 ?? 1 };
  return NAMED_BEZIERS[easing.type] ?? null;
}

/**
 * Intensité (Jitter) : 0 = linéaire, 1 = la courbe choisie. Les ordonnées des points de
 * contrôle glissent vers la diagonale ; un ressort perd son rebond. Maintien : inchangé.
 */
export function withIntensity(easing: Easing, intensity: number): Easing {
  const k = Math.min(1, Math.max(0, intensity));
  if (k >= 1) return easing;
  if (easing.type === "spring") return { type: "spring", bounce: round((easing.bounce ?? 0) * k) };
  const b = asBezier(easing);
  if (!b || easing.type === "linear") return easing;
  return bezier(
    round(b.x1),
    round(b.x1 + (b.y1 - b.x1) * k),
    round(b.x2),
    round(b.x2 + (b.y2 - b.x2) * k),
  );
}

const round = (v: number) => Math.round(v * 1000) / 1000;

function sameEasing(a: Easing, b: Easing): boolean {
  if (a.type === "spring" && b.type === "spring")
    return Math.abs((a.bounce ?? 0) - (b.bounce ?? 0)) < 1e-3;
  const pa = asBezier(a);
  const pb = asBezier(b);
  if (a.type === "hold" || b.type === "hold") return a.type === b.type;
  if (!pa || !pb) return false;
  return (
    Math.abs(pa.x1 - pb.x1) < 1e-3 &&
    Math.abs(pa.y1 - pb.y1) < 1e-3 &&
    Math.abs(pa.x2 - pb.x2) < 1e-3 &&
    Math.abs(pa.y2 - pb.y2) < 1e-3
  );
}

/** Préréglage correspondant à l'easing (clé de `easings.names.*`), ou « custom ». */
export function easingName(easing: Easing): string {
  return ALL_PRESETS.find((p) => sameEasing(p.easing, easing))?.id ?? "custom";
}

export function isPreset(easing: Easing, preset: Easing): boolean {
  return sameEasing(easing, preset);
}

/** Forme du point sur la timeline : losange = linéaire, carré = maintien, rond = easé. */
export type KeyShape = "diamond" | "circle" | "square";

export function keyShape(easing: Easing): KeyShape {
  if (easing.type === "linear") return "diamond";
  if (easing.type === "hold") return "square";
  return "circle";
}

/** Même règle que `default_easing` dans `crates/core/src/keyframes.rs`. */
export function defaultEasing(prop: PropPath): Easing {
  return prop === "volume_db" || prop === "text_reveal"
    ? { type: "linear" }
    : { type: "ease_in_out" };
}

/**
 * Courbe à envoyer avec un keyframe NEUF (réglage `animation.defaultEasing`) : `null` laisse le
 * moteur choisir (`defaultEasing`). Le volume et la révélation du texte restent linéaires. Un
 * keyframe REMPLACÉ doit recevoir `null` (il garde sa courbe, règle de V5).
 */
export function newKeyEasing(prop: PropPath): Easing | null {
  if (prop === "volume_db" || prop === "text_reveal") return null;
  const id = pref<string>("animation.defaultEasing");
  if (id === "smooth") return null;
  return MAIN_PRESETS.find((p) => p.id === id)?.easing ?? null;
}

/** Échantillons de la courbe pour un tracé SVG (`n` segments). */
export function samples(easing: Easing, n = 48): [number, number][] {
  const points: [number, number][] = [];
  for (let i = 0; i <= n; i++) {
    const t = i / n;
    if (easing.type === "hold") points.push([t, i === n ? 1 : 0]);
    else points.push([t, ease(easing, t)]);
  }
  return points;
}

// ---------------------------------------------------------------------------------------
// Bibliothèque de l'utilisateur (config de l'app, pas le projet)
// ---------------------------------------------------------------------------------------

export type UserEasing = { name: string; easing: Easing };

const LIBRARY_VERSION = 1;

export const userEasings = createStore<UserEasing[]>([]);

function isEasing(value: unknown): value is Easing {
  if (typeof value !== "object" || value === null) return false;
  const v = value as Record<string, unknown>;
  switch (v.type) {
    case "linear":
    case "hold":
    case "ease_in":
    case "ease_out":
    case "ease_in_out":
      return true;
    case "bezier":
      return (
        ["x1", "y1", "x2", "y2"].every((k) => Number.isFinite(v[k])) &&
        [v.x1, v.x2].every((x) => typeof x === "number" && x >= 0 && x <= 1)
      );
    case "spring":
      return typeof v.bounce === "number" && v.bounce >= 0 && v.bounce <= 1;
    default:
      return false;
  }
}

/** Lit le contenu de `easings.json` (pur, testé) : une entrée invalide est ignorée. */
export function parseLibrary(raw: unknown): UserEasing[] {
  if (typeof raw !== "object" || raw === null) return [];
  const list = (raw as { easings?: unknown }).easings;
  if (!Array.isArray(list)) return [];
  return list.flatMap((item): UserEasing[] => {
    if (typeof item !== "object" || item === null) return [];
    const { name, easing } = item as { name?: unknown; easing?: unknown };
    return typeof name === "string" && name.trim() && isEasing(easing)
      ? [{ name: name.trim(), easing }]
      : [];
  });
}

export function serializeLibrary(list: UserEasing[]): string {
  return JSON.stringify({ version: LIBRARY_VERSION, easings: list }, null, 2);
}

export async function loadUserEasings(): Promise<void> {
  const text = await commands.readUiConfig("easings").catch(() => null);
  if (!text) return;
  try {
    userEasings.set(parseLibrary(JSON.parse(text)));
  } catch {
    userEasings.set([]);
  }
}

/** Ajoute (ou remplace, même nom) une courbe et enregistre le fichier. */
export async function saveUserEasing(name: string, easing: Easing): Promise<void> {
  const next = [...userEasings.get().filter((e) => e.name !== name), { name, easing }];
  userEasings.set(next);
  await commands.writeUiConfig("easings", serializeLibrary(next));
}

export async function removeUserEasing(name: string): Promise<void> {
  const next = userEasings.get().filter((e) => e.name !== name);
  userEasings.set(next);
  await commands.writeUiConfig("easings", serializeLibrary(next));
}
