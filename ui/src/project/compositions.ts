import type {
  Command_Deserialize,
  ConformStrategy,
  Flicks,
  Project,
  Rational,
  Sequence,
} from "../bindings";
import { flicksToSeconds } from "../time";
import { mediaOf } from "./clipSource";
import { activeSequence } from "./useProject";

/**
 * Compositions (V1, knowledge/12) : préréglages de format, cadences, et commandes de
 * « Réglages de la composition ». Fonctions PURES, testées : elles préparent des transactions,
 * `dispatch` les valide.
 */

export type FormatPreset = {
  id: "youtube" | "vertical" | "square" | "portrait" | "threeFour" | "feed" | "cinema";
  labelKey: string;
  /** Usage affiché sous le nom (« YouTube », « Shorts, TikTok, Reels »…). */
  hintKey: string;
  width: number;
  height: number;
};

/** Préréglages visuels du brief (16:9, 9:16, 1:1, 4:5, 2.39:1), en 1080p. */
export const FORMAT_PRESETS: FormatPreset[] = [
  {
    id: "youtube",
    labelKey: "composition.presets.youtube",
    hintKey: "composition.presets.youtubeHint",
    width: 1920,
    height: 1080,
  },
  {
    id: "vertical",
    labelKey: "composition.presets.vertical",
    hintKey: "composition.presets.verticalHint",
    width: 1080,
    height: 1920,
  },
  {
    id: "square",
    labelKey: "composition.presets.square",
    hintKey: "composition.presets.squareHint",
    width: 1080,
    height: 1080,
  },
  {
    id: "portrait",
    labelKey: "composition.presets.portrait",
    hintKey: "composition.presets.portraitHint",
    width: 1080,
    height: 1350,
  },
  {
    id: "threeFour",
    labelKey: "composition.presets.threeFour",
    hintKey: "composition.presets.threeFourHint",
    width: 1080,
    height: 1440,
  },
  {
    id: "feed",
    labelKey: "composition.presets.feed",
    hintKey: "composition.presets.feedHint",
    width: 1080,
    height: 1300,
  },
  {
    id: "cinema",
    labelKey: "composition.presets.cinema",
    hintKey: "composition.presets.cinemaHint",
    width: 1920,
    height: 804,
  },
];

/** Cadences proposées (23,976 à 120), en rationnels exacts (jamais de flottant pour le temps). */
export const FRAME_RATES: Rational[] = [
  { num: 24000, den: 1001 },
  { num: 24, den: 1 },
  { num: 25, den: 1 },
  { num: 30000, den: 1001 },
  { num: 30, den: 1 },
  { num: 50, den: 1 },
  { num: 60000, den: 1001 },
  { num: 60, den: 1 },
  { num: 120, den: 1 },
];

export const CONFORM_STRATEGIES: ConformStrategy[] = ["fit", "fill", "keep_pixel_size"];

export function sameRate(a: Rational, b: Rational): boolean {
  return a.num * b.den === b.num * a.den;
}

/** « 30 », « 29,97 », « 23,976 » : la cadence lisible, dans la langue de l'interface. */
export function formatRate(fps: Rational, language: string): string {
  return new Intl.NumberFormat(language, { maximumFractionDigits: 3 }).format(fps.num / fps.den);
}

/** Cadence saisie à la main (« personnalisée ») → rationnel. 29,97 → 30000/1001. */
export function rateFromNumber(value: number): Rational | null {
  if (!Number.isFinite(value) || value <= 0 || value > 1000) return null;
  const known = FRAME_RATES.find((r) => Math.abs(r.num / r.den - value) < 0.0015);
  if (known) return known;
  const scaled = Math.round(value * 1000);
  return Number.isInteger(value) ? { num: value, den: 1 } : { num: scaled, den: 1000 };
}

/** Le préréglage qui correspond à une taille, s'il y en a un. */
export function presetFor(width: number, height: number): FormatPreset | undefined {
  return FORMAT_PRESETS.find((p) => p.width === width && p.height === height);
}

/** Ratio réduit (« 16:9 », « 9:16 », « 2.39:1 »). */
export function ratioLabel(width: number, height: number): string {
  const gcd = (a: number, b: number): number => (b === 0 ? a : gcd(b, a % b));
  const g = gcd(width, height);
  const [w, h] = [width / g, height / g];
  if (w <= 32 && h <= 32) return `${w}:${h}`;
  return `${(width / height).toFixed(2)}:1`;
}

/** Libellé court de format (« 1080p », « 4K », sinon « 1080×1920 »), pour le toast et le badge. */
export function sizeLabel(width: number, height: number): string {
  if (width >= height) {
    if (width === 3840 && height === 2160) return "4K";
    if (width / height > 1.7 && width / height < 1.8) return `${height}p`;
  }
  return `${width}×${height}`;
}

export type SettingsChange = {
  width: number;
  height: number;
  fps: Rational;
  conform: ConformStrategy;
};

/** La commande de « Réglages de la composition » (seulement ce qui change). */
export function settingsCommand(sequence: Sequence, change: SettingsChange): Command_Deserialize[] {
  const sizeChanged = change.width !== sequence.width || change.height !== sequence.height;
  const rateChanged = !sameRate(change.fps, sequence.fps);
  if (!sizeChanged && !rateChanged) return [];
  return [
    {
      type: "SetSequenceSettings",
      width: sizeChanged ? change.width : null,
      height: sizeChanged ? change.height : null,
      fps: rateChanged ? change.fps : null,
      auto_settings: null,
      conform: sizeChanged ? change.conform : null,
    },
  ];
}

/** Nom libre pour une nouvelle composition (« Composition 2 », « Composition 3 »…). */
export function nextSequenceName(project: Project, base: string): string {
  const names = new Set(project.sequences.map((s) => s.name));
  for (let n = project.sequences.length + 1; ; n++) {
    const name = `${base} ${n}`;
    if (!names.has(name)) return name;
  }
}

/** Média et instant (temps du média) à montrer pour la vignette d'un projet : l'image du
 * milieu de la séquence active, sur la piste vidéo la plus haute qui a un clip actif là. */
export function middleFrame(project: Project): { media: string; time: Flicks } | null {
  const sequence = activeSequence(project);
  if (!sequence) return null;
  let end = 0;
  for (const track of sequence.tracks)
    for (const clip of track.clips) end = Math.max(end, clip.timeline_start + clip.duration);
  if (end === 0) return null;
  const middle = Math.floor(end / 2);
  for (const track of sequence.tracks) {
    if (track.kind !== "video") continue;
    const clip = track.clips.find(
      (c) => c.enabled && c.timeline_start <= middle && middle < c.timeline_start + c.duration,
    );
    const media = clip ? mediaOf(clip) : null;
    if (clip && media) return { media, time: clip.source_in + (middle - clip.timeline_start) };
  }
  return null;
}

/** Durée de la séquence active, en secondes (carte d'un projet récent). */
export function projectDurationSeconds(project: Project): number {
  const sequence = activeSequence(project);
  if (!sequence) return 0;
  let end = 0;
  for (const track of sequence.tracks)
    for (const clip of track.clips) end = Math.max(end, clip.timeline_start + clip.duration);
  return flicksToSeconds(end);
}
