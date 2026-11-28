import type { ScaleMode } from "../../bindings";
import { framingRects, SAME_RATIO } from "./exportPlan";
import type { Preset } from "./exportShared";

export type Size = { width: number; height: number };

/** Rectangle en unités de l'image de la séquence (0..1 ; au-delà en mode « ajuster »). */
export type UnitRect = { x: number; y: number; w: number; h: number };

/** Coin de la pastille d'un cadre : alterné pour que des cadres centrés ne se chevauchent pas. */
export type Corner = "top-left" | "top-right" | "bottom-left" | "bottom-right";
const CORNERS: Corner[] = ["top-left", "top-right", "bottom-left", "bottom-right"];

/** Taille de l'image exportée : celle du préréglage, sinon celle de la séquence ; null en audio seul. */
export function presetSize(preset: Preset, sequence: Size): Size | null {
  const video = preset.settings.video;
  if (!video) return null;
  return video.width && video.height ? { width: video.width, height: video.height } : sequence;
}

function gcd(a: number, b: number): number {
  return b === 0 ? a : gcd(b, a % b);
}

/** « 16:9 », « 9:16 », « 4:5 » ; un rapport sans petite fraction s'écrit « 2.39:1 ». */
export function ratioLabel({ width, height }: Size): string {
  const w = Math.round(width);
  const h = Math.round(height);
  if (w <= 0 || h <= 0) return "";
  const d = gcd(w, h);
  if (w / d <= 32 && h / d <= 32) return `${w / d}:${h / d}`;
  return `${(w / h).toFixed(2)}:1`;
}

export function sameRatio(a: number, b: number): boolean {
  return Math.abs(a / b - 1) < SAME_RATIO;
}

/**
 * Partie de l'image de la séquence que couvre un format exporté, selon sa mise à l'échelle :
 * `fill` = le cadre est DANS l'image (le reste est coupé) ; `fit` = il la déborde (bandes).
 * Même règle que le schéma de cadrage (`framingRects`), donc que le rendu Rust.
 */
export function frameInImage(
  sequenceRatio: number,
  outputRatio: number,
  mode: ScaleMode,
): UnitRect {
  const { frameW, frameH, image } = framingRects(sequenceRatio, outputRatio, mode);
  return {
    x: (0 - image.x) / image.w,
    y: (0 - image.y) / image.h,
    w: frameW / image.w,
    h: frameH / image.h,
  };
}

export type FormatFrame = {
  /** Préréglage qu'un clic choisit : le préréglage courant s'il a ce rapport, sinon le premier. */
  presetId: string;
  label: string;
  rect: UnitRect;
  selected: boolean;
  /** Tous les préréglages de ce rapport sont refusés (format vertical d'un projet horizontal). */
  refused: boolean;
  corner: Corner;
};

/**
 * Cadres des formats dessinés sur l'image pendant l'export : un par rapport d'image (YouTube 1080p
 * et 4K n'en font qu'un), du plus grand au plus petit (les petits passent dessus et se cliquent
 * en premier). Les préréglages audio seul n'en ont pas.
 */
export function formatFrames(
  presets: Preset[],
  sequence: Size,
  selected: { id: string; mode: ScaleMode } | null,
  refused: ReadonlySet<string>,
): FormatFrame[] {
  if (sequence.width <= 0 || sequence.height <= 0) return [];
  const sequenceRatio = sequence.width / sequence.height;
  const groups: { ratio: number; size: Size; presets: Preset[] }[] = [];
  for (const preset of presets) {
    const size = presetSize(preset, sequence);
    if (!size || size.height <= 0) continue;
    const ratio = size.width / size.height;
    const group = groups.find((g) => sameRatio(g.ratio, ratio));
    if (group) group.presets.push(preset);
    else groups.push({ ratio, size, presets: [preset] });
  }
  const frames = groups.map((group) => {
    const current = group.presets.find((p) => p.id === selected?.id);
    const allowed = group.presets.filter((p) => !refused.has(p.id));
    const target = current ?? allowed[0] ?? group.presets[0];
    const mode =
      current && selected ? selected.mode : (target?.settings.video?.scale_mode ?? "fill");
    return {
      presetId: target?.id ?? "",
      label: ratioLabel(group.size),
      rect: frameInImage(sequenceRatio, group.ratio, mode),
      selected: current != null,
      refused: allowed.length === 0,
    };
  });
  frames.sort((a, b) => b.rect.w * b.rect.h - a.rect.w * a.rect.h);
  return frames.map((frame, i) => ({
    ...frame,
    corner: CORNERS[i % CORNERS.length] ?? "top-left",
  }));
}
