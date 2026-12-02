import raw from "../../../presets/captions.json";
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
 * Les valeurs sont dans `presets/captions.json` (racine du dépôt), le fichier que lit aussi Bob
 * (`crates/ai/src/caption_looks.rs`, outil `add_captions`) : `captionLook` et le Rust font le
 * même calcul (valeurs de référence communes dans les deux tests).
 */

export type CaptionStyleId = keyof typeof raw;

/** Ordre d'affichage : les styles d'origine, puis ceux tirés de l'étude TikTok (2026-11-30). */
export const CAPTION_STYLES: CaptionStyleId[] = [
  "pill",
  "karaoke",
  "word",
  "outline",
  "marker",
  "soft",
  "podcast",
  "news",
  "gaming",
  "streamer",
];

/** Style choisi pour la prochaine génération (le défaut est la pilule noire d'origine). */
export const captionStyleChoice = createStore<CaptionStyleId>("pill");

/** Mots par sous-titre au plus du style (`words` de `presets/captions.json`), comme `add_captions` de Bob ; `null` : au fil du texte. */
export function captionWords(id: CaptionStyleId): number | null {
  return SPECS[id].words ?? null;
}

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
  italic?: boolean;
  uppercase?: boolean;
  fill: string;
  stroke?: number;
  strokeColor?: string;
  shadow?: boolean;
  background?: { color: string; shape: string; radius?: number };
  highlight?: CaptionHighlight;
  /** Mots par sous-titre au plus (lu par Bob à la génération). */
  words?: number;
  /** Centre du bloc en part de la hauteur depuis le haut, en vertical seulement. */
  y?: number;
};

const SPECS: Record<CaptionStyleId, Spec> = raw as Record<CaptionStyleId, Spec>;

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
  // En vertical, 70 % centrés : le bord droit reste avant les boutons des réseaux (85 %).
  const maxWidth = Math.round(sequence.width * (vertical ? 0.7 : 0.85));
  const lineChars = vertical ? 16 : sequence.width > sequence.height * 1.2 ? 36 : 28;
  const fits = maxWidth / (lineChars * spec.em * (spec.highlight?.scale ?? 1));
  const size = Math.floor(Math.min(baseSize(sequence) * spec.size, fits));
  const stroke = Math.round(size * (spec.stroke ?? 0));
  const padding = Math.round(h * 0.01);
  const style: TextStylePatch_Deserialize = {
    font_family: spec.family,
    font_weight: spec.weight,
    italic: spec.italic ?? false,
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
  // Le bloc de deux lignes finit à 27 % du bas en vertical (zone sûre des réseaux à 25 %, plus la
  // hauteur réelle des lignes et le mot actif agrandi), à 5,6 % en large ; un style qui fixe sa
  // hauteur (`y`) la garde en vertical, sans descendre sous cette limite.
  const bottom = h * (vertical ? 0.23 : 0.444);
  const lowest = Math.floor(bottom - size * 1.2 - padding - stroke);
  const y =
    spec.y !== undefined && vertical ? Math.min(Math.round(spec.y * h - h / 2), lowest) : lowest;
  return {
    style,
    highlight: spec.highlight ?? null,
    position: { x: 0, y },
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
