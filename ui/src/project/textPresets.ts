import type {
  Animatable,
  Clip,
  Command_Deserialize,
  Easing,
  Rational,
  Sequence,
  TextStylePatch_Deserialize,
  Vec2,
} from "../bindings";
import { FLICKS_PER_SECOND } from "../time";

/**
 * Préréglages du texte (V3, knowledge/12) : modèles de titres, positions rapides, zones sûres,
 * animations d'entrée et de sortie. Ce ne sont QUE des données et des fonctions pures qui
 * produisent des commandes normales (styles, keyframes) : rien de nouveau dans le modèle,
 * l'agent peut faire exactement la même chose. Testé dans `textPresets.test.ts`.
 */

// ---------------------------------------------------------------------------------------
// Modèles de titres
// ---------------------------------------------------------------------------------------

export type TitleTemplate = "title" | "subtitle" | "lowerThird" | "endScreen" | "caption";

export const TITLE_TEMPLATES: TitleTemplate[] = [
  "title",
  "subtitle",
  "lowerThird",
  "endScreen",
  "caption",
];

/** Côté de référence pour les tailles : le petit côté de la séquence (1080 en 1080p et 9:16). */
function base(sequence: Sequence): number {
  return Math.min(sequence.width, sequence.height);
}

/** Style et position d'un modèle, adaptés au format de la séquence. */
export function templateStyle(
  template: TitleTemplate,
  sequence: Sequence,
): { style: TextStylePatch_Deserialize; position: Vec2 } {
  const b = base(sequence);
  const h = sequence.height;
  const w = sequence.width;
  const px = (ratio: number) => Math.round(b * ratio);
  const shadow = {
    enabled: true,
    color: "#00000099",
    offset: { x: 0, y: px(0.006) },
    blur: px(0.012),
  };
  switch (template) {
    case "title":
      return {
        style: {
          font_family: "Montserrat",
          font_weight: 900,
          font_size: px(0.11),
          uppercase: true,
          shadow,
          max_width: Math.round(w * 0.9),
        },
        position: { x: 0, y: 0 },
      };
    case "subtitle":
      return {
        style: {
          font_family: "Inter",
          font_weight: 600,
          font_size: px(0.05),
          max_width: Math.round(w * 0.85),
        },
        position: { x: 0, y: Math.round(h * 0.1) },
      };
    case "lowerThird":
      return {
        style: {
          font_family: "Poppins",
          font_weight: 700,
          font_size: px(0.042),
          align: "left",
          line_height: 1.25,
          background: {
            enabled: true,
            color: "#000000B3",
            shape: "box",
            padding: px(0.02),
            corner_radius: px(0.01),
          },
        },
        position: { x: Math.round(-w * 0.25), y: Math.round(h * 0.3) },
      };
    case "endScreen":
      return {
        style: {
          font_family: "DM Serif Display",
          font_weight: 400,
          font_size: px(0.1),
          max_width: Math.round(w * 0.85),
        },
        position: { x: 0, y: 0 },
      };
    case "caption":
      return {
        style: {
          font_family: "Inter",
          font_weight: 600,
          font_size: px(0.04),
          max_width: Math.round(w * 0.8),
          background: {
            enabled: true,
            color: "#000000B3",
            shape: "pill",
            padding: px(0.012),
            corner_radius: 0,
          },
        },
        position: { x: 0, y: Math.round(h * 0.38) },
      };
  }
}

// ---------------------------------------------------------------------------------------
// Positions rapides et zones sûres
// ---------------------------------------------------------------------------------------

export type QuickPosition = "top" | "center" | "lowerThird" | "captions" | "bottom";

export const QUICK_POSITIONS: QuickPosition[] = [
  "top",
  "center",
  "lowerThird",
  "captions",
  "bottom",
];

/** Position (décalage du centre, pixels de séquence) d'une position rapide. */
export function quickPosition(position: QuickPosition, sequence: Sequence): Vec2 {
  const h = sequence.height;
  switch (position) {
    case "top":
      return { x: 0, y: Math.round(-h * 0.35) };
    case "center":
      return { x: 0, y: 0 };
    case "lowerThird":
      return { x: 0, y: Math.round(h * 0.3) };
    // Sous-titres des formats verticaux : 65 % de la hauteur (knowledge/12).
    case "captions":
      return { x: 0, y: Math.round(h * 0.15) };
    case "bottom":
      return { x: 0, y: Math.round(h * 0.4) };
  }
}

export type SafeZone = "tiktok" | "reels" | "shorts" | "title";

export const SAFE_ZONES: SafeZone[] = ["tiktok", "reels", "shorts", "title"];

/**
 * Zone sûre en pixels de séquence (marges depuis chaque bord). Repères des réseaux pour du
 * 1080 × 1920 [?, pas de spécification officielle] : ~130 px en haut, 320 à 480 px en bas,
 * 120 à 164 px à droite, mis à l'échelle de la séquence. `title` : 5 % de chaque côté.
 */
export function safeZoneMargins(
  zone: SafeZone,
  sequence: Sequence,
): { top: number; right: number; bottom: number; left: number } {
  const sx = sequence.width / 1080;
  const sy = sequence.height / 1920;
  switch (zone) {
    case "tiktok":
      return { top: 130 * sy, right: 164 * sx, bottom: 480 * sy, left: 60 * sx };
    case "reels":
      return { top: 130 * sy, right: 120 * sx, bottom: 400 * sy, left: 60 * sx };
    case "shorts":
      return { top: 130 * sy, right: 120 * sx, bottom: 320 * sy, left: 60 * sx };
    case "title":
      return {
        top: sequence.height * 0.05,
        right: sequence.width * 0.05,
        bottom: sequence.height * 0.05,
        left: sequence.width * 0.05,
      };
  }
}

// ---------------------------------------------------------------------------------------
// Animations d'entrée et de sortie (des keyframes normales, V5 les rendra éditables)
// ---------------------------------------------------------------------------------------

export type TextAnimation =
  | "none"
  | "fade"
  | "slide"
  | "pop"
  | "typewriter"
  | "cascadeWords"
  | "cascadeLetters";

export const TEXT_ANIMATIONS: TextAnimation[] = [
  "none",
  "fade",
  "slide",
  "pop",
  "typewriter",
  "cascadeWords",
  "cascadeLetters",
];

/** Animations qui révèlent le texte unité par unité (délai réglable). */
export function isCascade(animation: TextAnimation): boolean {
  return (
    animation === "typewriter" || animation === "cascadeWords" || animation === "cascadeLetters"
  );
}

const EASE_OUT: Easing = { type: "ease_out" };
const EASE_IN: Easing = { type: "ease_in" };
const LINEAR: Easing = { type: "linear" };

function seconds(s: number): number {
  return Math.round(s * FLICKS_PER_SECOND);
}

/** Valeur posée d'une propriété : sa valeur fixe, ou celle de son premier keyframe. */
function restValue<T>(anim: Animatable<T> | undefined, fallback: T): T {
  if (!anim) return fallback;
  if (anim.type === "static") return anim.value;
  return anim.value[0]?.value ?? fallback;
}

/** Nombre de mots ou de lettres (même découpage que le moteur : les espaces séparent). */
export function unitCount(text: string, unit: "word" | "letter"): number {
  if (unit === "word") return text.split(/\s+/).filter(Boolean).length;
  return [...text].filter((c) => !/\s/.test(c)).length;
}

export type AnimationOptions = {
  /** Durée de l'animation (secondes). */
  duration: number;
  /** Délai entre deux unités pour les cascades et la machine à écrire (secondes). */
  delay: number;
};

export const DEFAULT_ANIMATION: AnimationOptions = { duration: 0.4, delay: 0.08 };

/**
 * Commandes d'une animation d'entrée (`side` = "in") ou de sortie ("out") sur un clip.
 * Aligne les instants sur les images de la séquence. `none` ne renvoie rien.
 */
export function animationCommands(
  clip: Clip,
  animation: TextAnimation,
  side: "in" | "out",
  fps: Rational,
  options: AnimationOptions = DEFAULT_ANIMATION,
): Command_Deserialize[] {
  if (animation === "none") return [];
  const frame = Math.round((FLICKS_PER_SECOND * fps.den) / fps.num);
  const snap = (t: number) => Math.min(clip.duration, Math.max(0, Math.round(t / frame) * frame));
  const length = Math.min(seconds(options.duration), clip.duration);
  // Instants : entrée de 0 à `length`, sortie de `duration - length` à `duration`.
  const from = side === "in" ? 0 : clip.duration - length;
  const to = side === "in" ? length : clip.duration;
  const at = (k: number) => snap(from + (to - from) * k);
  const key = (
    prop: "opacity" | "scale" | "position" | "text_reveal",
    time: number,
    value: number | Vec2,
    easing: Easing,
  ): Command_Deserialize => ({
    type: "SetKeyframe",
    clip: clip.id,
    prop,
    time,
    value,
    easing,
  });
  const opacity = restValue(clip.props.opacity, 1) ?? 1;
  const scale = restValue(clip.props.transform.scale, 1) ?? 1;
  const position = restValue(clip.props.transform.position, { x: 0, y: 0 });
  const pos = { x: position.x ?? 0, y: position.y ?? 0 };
  const inward = side === "in";
  switch (animation) {
    case "fade":
      return inward
        ? [key("opacity", at(0), 0, EASE_OUT), key("opacity", at(1), opacity, LINEAR)]
        : [key("opacity", at(0), opacity, EASE_IN), key("opacity", at(1), 0, LINEAR)];
    case "slide": {
      const lifted = { x: pos.x, y: pos.y + 80 };
      return inward
        ? [
            key("position", at(0), lifted, EASE_OUT),
            key("position", at(1), pos, LINEAR),
            key("opacity", at(0), 0, EASE_OUT),
            key("opacity", at(1), opacity, LINEAR),
          ]
        : [
            key("position", at(0), pos, EASE_IN),
            key("position", at(1), lifted, LINEAR),
            key("opacity", at(0), opacity, EASE_IN),
            key("opacity", at(1), 0, LINEAR),
          ];
    }
    case "pop":
      // 80 % → 110 % → 100 % (et l'inverse en sortie), l'opacité arrive vite.
      return inward
        ? [
            key("scale", at(0), scale * 0.8, EASE_OUT),
            key("scale", at(0.6), scale * 1.1, EASE_IN),
            key("scale", at(1), scale, LINEAR),
            key("opacity", at(0), 0, LINEAR),
            key("opacity", at(0.25), opacity, LINEAR),
          ]
        : [
            key("scale", at(0), scale, EASE_OUT),
            key("scale", at(0.4), scale * 1.1, EASE_IN),
            key("scale", at(1), scale * 0.8, LINEAR),
            key("opacity", at(0.75), opacity, LINEAR),
            key("opacity", at(1), 0, LINEAR),
          ];
    case "typewriter":
    case "cascadeWords":
    case "cascadeLetters": {
      if (clip.source.type !== "text") return [];
      const unit = animation === "cascadeWords" ? "word" : "letter";
      const effect = animation === "typewriter" ? "appear" : "slide";
      const count = Math.max(1, unitCount(clip.source.text, unit));
      // Durée totale = une unité par délai, sans dépasser le clip.
      const total = Math.min(seconds(options.delay) * count, clip.duration);
      const start = inward ? 0 : clip.duration - total;
      const end = inward ? total : clip.duration;
      return [
        {
          type: "SetTextStyle",
          clips: [clip.id],
          style: { reveal_unit: unit, reveal_effect: effect },
        },
        key("text_reveal", snap(start), inward ? 0 : 1, LINEAR),
        key("text_reveal", snap(end), inward ? 1 : 0, LINEAR),
      ];
    }
  }
}
