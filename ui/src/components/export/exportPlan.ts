import type { ScaleMode } from "../../bindings";

/** Image de la séquence posée dans le cadre exporté, en unités où le cadre vaut `frameW` × 1. */
export type FramingRects = {
  frameW: number;
  frameH: number;
  /** Rectangle de l'image (centré sur le cadre), plus grand que le cadre si elle est recadrée. */
  image: { x: number; y: number; w: number; h: number };
};

/**
 * Où tombe l'image de la séquence dans le format exporté, selon la mise à l'échelle du moteur :
 * `fill` remplit le cadre (le surplus est coupé), `fit` tient entier (bandes), `stretch` déforme.
 * Même règle que le rendu Rust ; sert au petit schéma du billet d'export.
 */
export function framingRects(
  sequenceRatio: number,
  outputRatio: number,
  mode: ScaleMode,
): FramingRects {
  const frameW = outputRatio;
  const frameH = 1;
  let w = frameW;
  let h = frameH;
  if (mode !== "stretch") {
    // Échelle appliquée à une image de hauteur 1 et de largeur `sequenceRatio`.
    const scale =
      mode === "fill"
        ? Math.max(frameW / sequenceRatio, frameH)
        : Math.min(frameW / sequenceRatio, frameH);
    w = sequenceRatio * scale;
    h = scale;
  }
  return { frameW, frameH, image: { x: (frameW - w) / 2, y: (frameH - h) / 2, w, h } };
}

/** Ce qui arrive à l'image : rien, ou la clé de la phrase qui le dit (`export.framing.*`). */
export type FramingEffect = "same" | "cropSides" | "cropTop" | "barsTop" | "barsSides" | "stretch";

export const SAME_RATIO = 0.005;

export function framingEffect(
  sequenceRatio: number,
  outputRatio: number,
  mode: ScaleMode,
): FramingEffect {
  if (Math.abs(sequenceRatio / outputRatio - 1) < SAME_RATIO) return "same";
  if (mode === "stretch") return "stretch";
  // Sortie plus étroite que la séquence : l'image est plus large que le cadre.
  const narrower = outputRatio < sequenceRatio;
  if (mode === "fill") return narrower ? "cropSides" : "cropTop";
  return narrower ? "barsTop" : "barsSides";
}

/** « 1:05 », « 0:12 » : repère de temps d'une plage, sans fraction de seconde. */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}
