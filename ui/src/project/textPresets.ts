import type {
  Animatable,
  Clip,
  Command_Deserialize,
  Easing,
  Rational,
  Sequence,
  TextStyle,
  TextStylePatch_Deserialize,
  Vec2,
} from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import type { Size } from "./graphicSizes";

/**
 * Préréglages du texte (V3, knowledge/12) : modèles de titres, styles prêts, position en grille, zones sûres,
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
// Styles prêts (Scène, 0.6.1) : l'apparence seule, ni la taille ni la place du texte
// ---------------------------------------------------------------------------------------

export type TextLook = "bold" | "blackBand" | "yellow" | "outline" | "serif" | "redBand";

/** Ordre de la grille 3 × 2 de l'Inspector. */
export const TEXT_LOOKS: TextLook[] = [
  "bold",
  "blackBand",
  "yellow",
  "outline",
  "serif",
  "redBand",
];

/** Rouge Bobine, le même que la marque. */
const BOBINE_RED = "#C8002AFF";

/**
 * Patch d'un style prêt, à la taille de police du texte (bandeau, contour et ombre en
 * dépendent). Chaque style pose TOUTE l'apparence (police, remplissage, contour, ombre, halo,
 * fond, couches en plus) : passer de « Bandeau noir » à « Jaune » retire le bandeau. Taille,
 * alignement et place du texte ne bougent pas. Pas d'italique : le moteur n'en synthétise pas
 * et aucune police embarquée n'a de fichier italique (l'aperçu mentirait).
 */
export function lookStyle(look: TextLook, fontSize: number): TextStylePatch_Deserialize {
  const px = (ratio: number) => Math.max(1, Math.round(fontSize * ratio));
  const shadow = {
    enabled: true,
    color: "#00000099",
    offset: { x: 0, y: px(0.05) },
    blur: px(0.1),
  };
  const band = (color: string) => ({
    enabled: true,
    color,
    shape: "box" as const,
    padding: px(0.25),
    corner_radius: px(0.08),
  });
  const plain: TextStylePatch_Deserialize = {
    font_family: "Montserrat",
    font_weight: 800,
    italic: false,
    uppercase: false,
    fill: { type: "solid", color: "#FFFFFFFF" },
    stroke: { enabled: false, color: "#FFFFFFFF", width: px(0.04) },
    shadow: { ...shadow, enabled: false },
    glow: { enabled: false, color: "#FFFFFFFF", radius: 0 },
    background: { ...band("#000000FF"), enabled: false },
    extra_strokes: [],
    extra_shadows: [],
  };
  switch (look) {
    case "bold":
      return { ...plain, shadow };
    case "blackBand":
      return { ...plain, background: band("#000000FF") };
    case "yellow":
      return { ...plain, fill: { type: "solid", color: "#FFD60AFF" }, shadow };
    case "outline":
      return {
        ...plain,
        fill: { type: "solid", color: "#FFFFFF00" },
        stroke: { enabled: true, color: "#FFFFFFFF", width: px(0.04) },
      };
    case "serif":
      return { ...plain, font_family: "DM Serif Display", font_weight: 400, shadow };
    case "redBand":
      return { ...plain, background: band(BOBINE_RED) };
  }
}

/** « #fff », « #FFFFFF » et « #ffffffff » se comparent ainsi. */
function rgba(color: string | undefined): string {
  const hex = (color ?? "").toUpperCase();
  return hex.length === 7 ? `${hex}FF` : hex;
}

/**
 * Le style prêt que le texte porte encore (police, remplissage, contour, ombre, fond), sinon
 * `null` : la vignette active de l'Inspector. Retoucher un de ces réglages à la main l'éteint.
 */
export function lookOf(style: TextStyle): TextLook | null {
  const fill = style.fill.type === "solid" ? rgba(style.fill.color) : null;
  return (
    TEXT_LOOKS.find((look) => {
      const want = lookStyle(look, style.font_size ?? 96);
      const wantFill = want.fill?.type === "solid" ? rgba(want.fill.color) : null;
      return (
        style.font_family === want.font_family &&
        style.font_weight === want.font_weight &&
        fill === wantFill &&
        style.stroke.enabled === want.stroke?.enabled &&
        style.shadow.enabled === want.shadow?.enabled &&
        style.background.enabled === want.background?.enabled &&
        (!style.background.enabled || rgba(style.background.color) === rgba(want.background?.color))
      );
    }) ?? null
  );
}

// ---------------------------------------------------------------------------------------
// Position en grille 3 × 3 et zones sûres
// ---------------------------------------------------------------------------------------

/** Case de la grille de position : colonne et rangée de 0 à 2 (1 = centre). */
export type GridCell = { col: number; row: number };

type Point = { x: number; y: number };

/** Marge des cases du bord : la zone sûre des titres (5 % de chaque côté). */
const GRID_MARGIN = 0.05;

/**
 * Position (décalage du centre, pixels de séquence) qui met un calque de taille `size` dans
 * une case : centré, ou collé à la marge de 5 % du bord. Un calque plus grand que la place
 * reste centré sur cet axe.
 */
export function cellPosition(cell: GridCell, sequence: Sequence, size: Size): Point {
  const room = (frame: number, layer: number) =>
    Math.max(0, frame / 2 - frame * GRID_MARGIN - layer / 2);
  return {
    x: Math.round((cell.col - 1) * room(sequence.width, size.width)),
    y: Math.round((cell.row - 1) * room(sequence.height, size.height)),
  };
}

/** La case où le calque est posé (à un pixel près), sinon `null` (posé à la main). */
export function cellOf(position: Point, sequence: Sequence, size: Size): GridCell | null {
  for (let row = 0; row < 3; row++) {
    for (let col = 0; col < 3; col++) {
      const at = cellPosition({ col, row }, sequence, size);
      if (Math.abs(at.x - position.x) <= 1 && Math.abs(at.y - position.y) <= 1) {
        return { col, row };
      }
    }
  }
  return null;
}

export type SafeZone = "tiktok" | "reels" | "shorts" | "title";

export const SAFE_ZONES: SafeZone[] = ["tiktok", "reels", "shorts", "title"];

type Margins = { top: number; right: number; bottom: number; left: number };

/** Interface des réseaux sur un écran de 1080 × 1920 [?, pas de spécification officielle]. */
const PHONE = { width: 1080, height: 1920 };
const PHONE_UI: Record<Exclude<SafeZone, "title">, Margins> = {
  tiktok: { top: 130, right: 164, bottom: 480, left: 60 },
  reels: { top: 130, right: 120, bottom: 400, left: 60 },
  shorts: { top: 130, right: 120, bottom: 320, left: 60 },
};

/**
 * Zone sûre en pixels de séquence (marges depuis chaque bord). `title` : 5 % de chaque côté.
 * Réseaux : la séquence est posée dans l'écran du téléphone comme le fait l'app (ajustée et
 * centrée, bandes noires autour) et on ne garde de l'interface que ce qui recouvre l'image. Une
 * séquence 16:9 n'a donc de marges que sur les côtés, jamais étirées en hauteur (hotfix 0.6.7).
 */
export function safeZoneMargins(zone: SafeZone, sequence: Sequence): Margins {
  if (zone === "title") {
    return {
      top: sequence.height * 0.05,
      right: sequence.width * 0.05,
      bottom: sequence.height * 0.05,
      left: sequence.width * 0.05,
    };
  }
  const ui = PHONE_UI[zone];
  const k = Math.min(PHONE.width / sequence.width, PHONE.height / sequence.height);
  const x = (PHONE.width - sequence.width * k) / 2;
  const y = (PHONE.height - sequence.height * k) / 2;
  return {
    top: Math.max(0, ui.top - y) / k,
    right: Math.max(0, ui.right - x) / k,
    bottom: Math.max(0, ui.bottom - y) / k,
    left: Math.max(0, ui.left - x) / k,
  };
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
