import type {
  CaptionHighlight,
  Command_Deserialize,
  Sequence,
  TextStyle,
  TextStylePatch_Deserialize,
  Track,
  Vec2,
} from "../bindings";
import { createStore } from "../lib/store";

/**
 * Styles prêts des sous-titres (0.6.3) : de la DONNÉE (un style de texte et une mise en valeur du
 * mot actif), jamais du code par style. Un clic = UNE commande `SetCaptionStyle` sur toute la
 * piste (une étape d'annulation). Le karaoké est dessiné par le moteur de texte (animateurs de
 * mot), le même au lecteur et à l'export ; ici seulement les valeurs.
 */

export type CaptionStyleId = "pill" | "karaoke" | "word" | "outline" | "marker" | "soft";

export const CAPTION_STYLES: CaptionStyleId[] = [
  "pill",
  "karaoke",
  "word",
  "outline",
  "marker",
  "soft",
];

/** Style choisi pour la prochaine génération (le défaut est la pilule noire d'origine). */
export const captionStyleChoice = createStore<CaptionStyleId>("pill");

export type CaptionLook = {
  style: TextStylePatch_Deserialize;
  highlight: CaptionHighlight | null;
  /** Centre du bloc : il finit au-dessus de la zone sûre, quelle que soit la taille du style. */
  position: Vec2;
};

type Spec = {
  family: string;
  weight: number;
  /** Taille relative à la taille de base du format. */
  size: number;
  /** Largeur moyenne d'un caractère, en em : borne la taille pour que deux lignes tiennent entre les marges. */
  em: number;
  uppercase?: boolean;
  fill: string;
  stroke?: number;
  strokeColor?: string;
  shadow?: boolean;
  background?: { color: string; shape: "pill" | "box"; radius?: number };
  highlight?: { mode: "accent" | "single"; color: string; scale: number };
};

const SPECS: Record<CaptionStyleId, Spec> = {
  pill: {
    family: "Inter",
    weight: 700,
    em: 0.58,
    size: 1,
    fill: "#FFFFFF",
    background: { color: "#000000B3", shape: "pill" },
  },
  karaoke: {
    family: "Montserrat",
    weight: 900,
    em: 0.78,
    size: 1.15,
    uppercase: true,
    fill: "#FFFFFF",
    stroke: 0.1,
    shadow: true,
    highlight: { mode: "accent", color: "#FFE600", scale: 1.12 },
  },
  word: {
    family: "Anton",
    weight: 400,
    em: 0.5,
    size: 1.4,
    uppercase: true,
    fill: "#FFFFFF",
    stroke: 0.1,
    shadow: true,
    highlight: { mode: "single", color: "#FFE600", scale: 1.1 },
  },
  outline: {
    family: "Poppins",
    weight: 800,
    em: 0.64,
    size: 1.1,
    fill: "#111111",
    stroke: 0.16,
    strokeColor: "#FFFFFF",
  },
  marker: {
    family: "Poppins",
    weight: 700,
    em: 0.62,
    size: 1,
    fill: "#111111",
    background: { color: "#FFE600", shape: "box", radius: 0.2 },
    highlight: { mode: "accent", color: "#E5142B", scale: 1 },
  },
  soft: {
    family: "DM Serif Display",
    weight: 400,
    em: 0.5,
    size: 1.15,
    fill: "#FFFFFF",
    shadow: true,
  },
};

/** Côté de base des tailles : même formule que la génération (`editor_ai::captions::generate`). */
function baseSize(sequence: Sequence): number {
  const vertical = sequence.height > sequence.width;
  return sequence.height * (vertical ? 0.035 : 0.045);
}

/** Le style, adapté au format de la séquence (tailles en pixels de séquence). */
export function captionLook(id: CaptionStyleId, sequence: Sequence): CaptionLook {
  const spec = SPECS[id];
  const h = sequence.height;
  const vertical = h > sequence.width;
  // Jamais plus grand que ce qui laisse tenir une ligne pleine (`captions::line_chars`) entre les
  // marges : sinon le texte passerait sur trois lignes et déborderait de la zone sûre.
  const maxWidth = Math.round(sequence.width * 0.85);
  const lineChars = vertical ? 20 : sequence.width > sequence.height * 1.2 ? 36 : 28;
  const fits = maxWidth / (lineChars * spec.em * (spec.highlight?.scale ?? 1));
  const size = Math.floor(Math.min(baseSize(sequence) * spec.size, fits));
  const stroke = Math.round(size * (spec.stroke ?? 0));
  const padding = Math.round(h * 0.01);
  const style: TextStylePatch_Deserialize = {
    font_family: spec.family,
    font_weight: spec.weight,
    italic: false,
    font_size: size,
    fill: { type: "solid", color: spec.fill },
    stroke: { enabled: stroke > 0, color: spec.strokeColor ?? "#000000", width: stroke },
    shadow: {
      enabled: spec.shadow ?? false,
      color: "#00000099",
      offset: { x: 0, y: Math.round(size * 0.06) },
      blur: Math.round(size * 0.1),
    },
    glow: { enabled: false, color: "#FFFFFFAA", radius: 16 },
    background: {
      enabled: spec.background !== undefined,
      color: spec.background?.color ?? "#000000B3",
      shape: spec.background?.shape === "box" ? "box" : "pill",
      padding,
      corner_radius: Math.round(size * (spec.background?.radius ?? 0)),
    },
    uppercase: spec.uppercase ?? false,
    max_width: maxWidth,
  };
  // Le bloc de deux lignes finit à 25 % du bas en vertical (zone sûre des réseaux), à 5,6 % en large.
  const bottom = h * (vertical ? 0.25 : 0.444);
  return {
    style,
    highlight: spec.highlight ?? null,
    position: { x: 0, y: Math.floor(bottom - size * 1.2 - padding - stroke) },
  };
}

/** Applique le style à TOUTE la piste de sous-titres : une commande, une étape d'annulation. */
export function applyStyleCommand(
  track: Pick<Track, "id">,
  id: CaptionStyleId,
  sequence: Sequence,
): Command_Deserialize {
  const look = captionLook(id, sequence);
  return {
    type: "SetCaptionStyle",
    track: track.id,
    style: look.style,
    highlight: look.highlight,
    position: look.position,
  };
}

/** Le style prêt dont ce sous-titre porte la police, la graisse et la mise en valeur, sinon `null`. */
export function captionStyleOf(
  style: Pick<TextStyle, "font_family" | "font_weight">,
  highlight: CaptionHighlight | null | undefined,
): CaptionStyleId | null {
  return (
    CAPTION_STYLES.find((id) => {
      const spec = SPECS[id];
      return (
        spec.family === style.font_family &&
        spec.weight === style.font_weight &&
        (spec.highlight?.mode ?? null) === (highlight?.mode ?? null) &&
        (spec.highlight?.color ?? null) === (highlight?.color ?? null)
      );
    }) ?? null
  );
}
