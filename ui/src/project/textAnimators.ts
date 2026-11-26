import type {
  Animatable,
  AnimatorUnit,
  Clip,
  Command_Deserialize,
  Easing,
  PathPoint,
  SelectorOrder,
  SelectorShape,
  TextAnimator,
  TextPath,
} from "../bindings";
import { FLICKS_PER_SECOND } from "../time";

/**
 * Animateurs de texte (0.3) : un animateur choisit des lettres, des mots ou des lignes par une
 * plage et change leur apparence (décalage, opacité, échelle, rotation, flou, couleur,
 * interlettrage) selon leur part de sélection. Le rendu est en Rust (`editor-graphics`) ; ici,
 * seulement des données et des fonctions pures qui produisent des commandes normales
 * (`SetTextAnimators`, `SetTextPath`) : l'agent peut faire exactement la même chose. Les
 * préréglages de titres animés ne sont QUE des listes d'animateurs. Testé dans
 * `textAnimators.test.ts`.
 */

export const ANIMATOR_UNITS: AnimatorUnit[] = ["letter", "word", "line"];
export const SELECTOR_SHAPES: SelectorShape[] = [
  "square",
  "ramp_up",
  "ramp_down",
  "triangle",
  "round",
  "smooth",
];
export const SELECTOR_ORDERS: SelectorOrder[] = ["normal", "reverse", "random", "from_center"];

/** Paramètres animables (`PropPath` `{ text_animator: { animator, param } }`). */
export type AnimatorNumberParam =
  | "start"
  | "end"
  | "offset"
  | "amount"
  | "opacity"
  | "scale"
  | "rotation"
  | "blur"
  | "tracking";
export const ANIMATOR_NUMBER_PARAMS: AnimatorNumberParam[] = [
  "start",
  "end",
  "offset",
  "amount",
  "opacity",
  "scale",
  "rotation",
  "blur",
  "tracking",
];

const still = <T>(value: T): Animatable<T> => ({ type: "static", value });

/** Animateur neutre : sélectionne tout et ne change rien. */
export function newAnimator(id: string, name = ""): TextAnimator {
  return {
    id,
    name,
    enabled: true,
    unit: "letter",
    range_units: "percent",
    start: still(0),
    end: still(100),
    offset: still(0),
    shape: "square",
    easing: { type: "linear" },
    order: "normal",
    seed: 0,
    amount: still(1),
    position: still({ x: 0, y: 0 }),
    opacity: still(1),
    scale: still(1),
    rotation: still(0),
    blur: still(0),
    tracking: still(0),
    fill: null,
  };
}

export function animatorsOf(clip: Clip): TextAnimator[] {
  return clip.source.type === "text" ? (clip.source.animators ?? []) : [];
}

export function textPathOf(clip: Clip): TextPath | null {
  return clip.source.type === "text" ? (clip.source.path ?? null) : null;
}

/** Id libre (unique dans le clip) pour un nouvel animateur. */
export function nextAnimatorId(list: TextAnimator[]): string {
  let n = list.length + 1;
  while (list.some((a) => a.id === `a${n}`)) n += 1;
  return `a${n}`;
}

export function setAnimators(clip: string, animators: TextAnimator[]): Command_Deserialize {
  return { type: "SetTextAnimators", clip, animators };
}

export function moveAnimator(list: TextAnimator[], id: string, to: number): TextAnimator[] {
  const from = list.findIndex((a) => a.id === id);
  const moved = list[from];
  if (from < 0 || !moved) return list;
  const rest = list.filter((a) => a.id !== id);
  const index = Math.max(0, Math.min(to, rest.length));
  return [...rest.slice(0, index), moved, ...rest.slice(index)];
}

export function patchAnimator(
  list: TextAnimator[],
  id: string,
  patch: Partial<TextAnimator>,
): TextAnimator[] {
  return list.map((a) => (a.id === id ? { ...a, ...patch } : a));
}

// ---------------------------------------------------------------------------------------
// Préréglages de titres animés : des données (un animateur chacun), rien de spécial au rendu
// ---------------------------------------------------------------------------------------

export type TitlePreset =
  | "typewriter"
  | "wordAppear"
  | "cascadeUp"
  | "bounce"
  | "blurIn"
  | "lineSlide"
  | "wordPop"
  | "trackingIn"
  | "randomLetters"
  | "fromCenter"
  | "wave";

/** Ce qu'on balaie en keyframes : la plage (`offset`, `start`) ou l'intensité. */
type Sweep = "offset" | "start" | "amount";

type PresetSpec = {
  unit: AnimatorUnit;
  shape: SelectorShape;
  order?: SelectorOrder;
  seed?: number;
  easing?: Easing;
  /** Largeur de la plage, en % des unités : les unités qui s'animent en même temps. */
  spread: number;
  sweep: Sweep;
  /** Durée du balayage en secondes ; `clip` = toute la durée du clip (boucle continue). */
  seconds: number | "clip";
  /** État de départ des unités pas encore entrées. Distances en em (× taille du texte). */
  props: {
    opacity?: number;
    scale?: number;
    rotation?: number;
    blurEm?: number;
    trackingEm?: number;
    positionEm?: { x: number; y: number };
  };
};

/** Léger dépassement en fin de course (les unités vont un peu plus loin, puis se posent). */
const OVERSHOOT: Easing = { type: "bezier", x1: 0.36, y1: -0.56, x2: 0.64, y2: 1 };

const PRESETS: Record<TitlePreset, PresetSpec> = {
  typewriter: {
    unit: "letter",
    shape: "square",
    spread: 100,
    sweep: "start",
    seconds: 1.5,
    props: { opacity: 0 },
  },
  wordAppear: {
    unit: "word",
    shape: "ramp_up",
    spread: 20,
    sweep: "offset",
    seconds: 0.8,
    props: { opacity: 0 },
  },
  cascadeUp: {
    unit: "letter",
    shape: "ramp_up",
    spread: 30,
    sweep: "offset",
    seconds: 1,
    props: { opacity: 0, positionEm: { x: 0, y: 0.6 } },
  },
  bounce: {
    unit: "letter",
    shape: "ramp_up",
    easing: OVERSHOOT,
    spread: 25,
    sweep: "offset",
    seconds: 1,
    props: { opacity: 0, positionEm: { x: 0, y: -0.8 } },
  },
  blurIn: {
    unit: "letter",
    shape: "ramp_up",
    spread: 40,
    sweep: "offset",
    seconds: 1,
    props: { opacity: 0, scale: 1.2, blurEm: 0.3 },
  },
  lineSlide: {
    unit: "line",
    shape: "ramp_up",
    spread: 50,
    sweep: "offset",
    seconds: 0.8,
    props: { opacity: 0, positionEm: { x: -1.5, y: 0 } },
  },
  wordPop: {
    unit: "word",
    shape: "ramp_up",
    easing: OVERSHOOT,
    spread: 25,
    sweep: "offset",
    seconds: 0.7,
    props: { scale: 0 },
  },
  trackingIn: {
    unit: "letter",
    shape: "square",
    easing: { type: "ease_out" },
    spread: 100,
    sweep: "amount",
    seconds: 1.2,
    props: { opacity: 0, trackingEm: 0.5 },
  },
  randomLetters: {
    unit: "letter",
    shape: "ramp_up",
    order: "random",
    seed: 7,
    spread: 30,
    sweep: "offset",
    seconds: 1.2,
    props: { opacity: 0 },
  },
  fromCenter: {
    unit: "letter",
    shape: "ramp_up",
    order: "from_center",
    spread: 40,
    sweep: "offset",
    seconds: 1,
    props: { opacity: 0, scale: 0.6 },
  },
  wave: {
    unit: "letter",
    shape: "smooth",
    spread: 30,
    sweep: "offset",
    seconds: "clip",
    props: { positionEm: { x: 0, y: -0.3 } },
  },
};

export const TITLE_PRESETS = Object.keys(PRESETS) as TitlePreset[];

function keys(from: number, to: number, end: number, easing: Easing): Animatable<number> {
  return {
    type: "keyframed",
    value: [
      { time: 0, value: from, easing },
      { time: end, value: to, easing: { type: "linear" } },
    ],
  };
}

/**
 * Animateurs d'un préréglage pour un texte de `fontSize` px dans un clip de `duration` flicks.
 * Le balayage dure `seconds`, raccourci si le clip est plus court.
 */
export function presetAnimators(
  preset: TitlePreset,
  fontSize: number,
  duration: number,
): TextAnimator[] {
  const spec = PRESETS[preset];
  const seconds = spec.seconds === "clip" ? duration / FLICKS_PER_SECOND : spec.seconds;
  const end = Math.max(1, Math.min(duration, Math.round(seconds * FLICKS_PER_SECOND)));
  const em = (v: number) => Math.round(v * fontSize * 10) / 10;
  const a = newAnimator("a1", "");
  a.unit = spec.unit;
  a.shape = spec.shape;
  a.order = spec.order ?? "normal";
  a.seed = spec.seed ?? 0;
  a.easing = spec.easing ?? { type: "linear" };
  const p = spec.props;
  if (p.opacity !== undefined) a.opacity = still(p.opacity);
  if (p.scale !== undefined) a.scale = still(p.scale);
  if (p.rotation !== undefined) a.rotation = still(p.rotation);
  if (p.blurEm !== undefined) a.blur = still(em(p.blurEm));
  if (p.trackingEm !== undefined) a.tracking = still(em(p.trackingEm));
  if (p.positionEm) a.position = still({ x: em(p.positionEm.x), y: em(p.positionEm.y) });
  // La plage balaie le texte : les unités pas encore atteintes gardent l'état de départ, celles
  // qu'elle a dépassées sont posées.
  const linear: Easing = { type: "linear" };
  switch (spec.sweep) {
    case "offset":
      a.start = still(0);
      a.end = still(spec.spread);
      a.offset = keys(-spec.spread, 100, end, linear);
      break;
    case "start":
      a.end = still(100);
      a.start = keys(0, 100, end, linear);
      break;
    case "amount":
      a.amount = keys(1, 0, end, { type: "ease_out" });
      break;
  }
  return [a];
}

/** Applique un préréglage : remplace les animateurs du clip (une étape d'annulation). */
export function presetCommand(clip: Clip, preset: TitlePreset): Command_Deserialize | null {
  if (clip.source.type !== "text") return null;
  return setAnimators(
    clip.id,
    presetAnimators(preset, clip.source.style.font_size ?? 96, clip.duration),
  );
}

// ---------------------------------------------------------------------------------------
// Texte sur un tracé : formes de départ (le tracé reste éditable par l'agent ou les outils)
// ---------------------------------------------------------------------------------------

export type PathPreset = "arcUp" | "arcDown" | "circle" | "wave";
export const PATH_PRESETS: PathPreset[] = ["arcUp", "arcDown", "circle", "wave"];

const point = (x: number, y: number, hx = 0, hy = 0): PathPoint => ({
  position: still({ x, y }),
  in_handle: still({ x: -hx, y: -hy }),
  out_handle: still({ x: hx, y: hy }),
});

/** Tracé d'une forme de départ, à la taille d'un texte large de `width` px. */
export function presetPath(preset: PathPreset, width: number): TextPath {
  const w = Math.max(200, Math.round(width));
  const h = w / 2;
  const r = Math.round(w / Math.PI); // un cercle dont le tour fait à peu près la largeur
  const k = 0.5523; // poignées d'un quart de cercle en Bézier
  const offset = still(0);
  switch (preset) {
    case "arcUp":
      return {
        points: [point(-h, h / 2, 0, -h * 0.55), point(h, h / 2, 0, h * 0.55)],
        closed: false,
        offset,
      };
    case "arcDown":
      return {
        points: [point(-h, -h / 2, 0, h * 0.55), point(h, -h / 2, 0, -h * 0.55)],
        closed: false,
        offset,
      };
    case "circle":
      // Départ en bas, sens horaire : un texte centré se pose en haut du cercle.
      return {
        points: [
          point(0, r, -r * k, 0),
          point(-r, 0, 0, -r * k),
          point(0, -r, r * k, 0),
          point(r, 0, 0, r * k),
        ],
        closed: true,
        offset,
      };
    case "wave":
      return {
        points: [
          point(-h, 0, w / 8, -w / 8),
          point(0, 0, w / 8, w / 8),
          point(h, 0, w / 8, -w / 8),
        ],
        closed: false,
        offset,
      };
  }
}

export function setPath(clip: string, path: TextPath | null): Command_Deserialize {
  return { type: "SetTextPath", clip, path };
}
