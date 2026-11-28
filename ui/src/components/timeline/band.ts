import type { Clip, Sequence } from "../../bindings";
import { isRetimed, sourceTimeAt } from "../../project/clipTiming";
import { flicksToSeconds } from "../../time";

/**
 * Bande de la Scène (0.6.1) : la séquence ENTIÈRE sur la largeur du panneau, sans zoom. Ce
 * module est pur (testé) : rangées, ticks de la règle, plans de la bande d'images, pastilles
 * des titres, son de la voix et ce qui est sous le pointeur. Le dessin est dans `bandDraw.ts`,
 * les gestes et l'affichage dans `BandView.tsx`.
 */

/** Marge à gauche et à droite de la bande. */
export const BAND_PAD = 16;
/** Écart entre deux plans de la bande d'images. */
export const PLAN_GAP = 3;

export type Lane = { y: number; h: number };
export type BandLayout = { ruler: Lane; pills: Lane; strip: Lane; wave: Lane };

const RULER_H = 18;
const PILLS_H = 20;
const WAVE_H = 34;
const MIN_STRIP = 40;
const MAX_STRIP = 96;

/** Rangées de la bande dans une zone de `height` px : la bande d'images prend le reste (≤ 96). */
export function bandLayout(height: number): BandLayout {
  const ruler = { y: 0, h: RULER_H };
  const pills = { y: RULER_H + 4, h: PILLS_H };
  const stripY = pills.y + PILLS_H + 6;
  const rest = height - stripY - 6 - WAVE_H - 10;
  const strip = { y: stripY, h: Math.max(MIN_STRIP, Math.min(MAX_STRIP, rest)) };
  const wave = { y: strip.y + strip.h + 6, h: WAVE_H };
  return { ruler, pills, strip, wave };
}

/** Durée montrée : la fin du dernier clip, au moins 10 s (une séquence vide garde une règle). */
export function bandDuration(sequence: Sequence | null): number {
  let end = 0;
  for (const track of sequence?.tracks ?? []) {
    for (const clip of track.clips) end = Math.max(end, clip.timeline_start + clip.duration);
  }
  return Math.max(10, flicksToSeconds(end));
}

export function bandX(seconds: number, duration: number, width: number): number {
  const inner = Math.max(1, width - 2 * BAND_PAD);
  return BAND_PAD + (seconds / duration) * inner;
}

/** Instant sous `x`, borné à la séquence. */
export function bandTime(x: number, duration: number, width: number): number {
  const inner = Math.max(1, width - 2 * BAND_PAD);
  return Math.min(duration, Math.max(0, ((x - BAND_PAD) / inner) * duration));
}

/** Pas de la règle (secondes) : des repères lisibles, jamais plus serrés que `minPx`. */
const STEPS = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600];

export function bandTickStep(duration: number, width: number, minPx = 72): number {
  const inner = Math.max(1, width - 2 * BAND_PAD);
  const px = inner / duration;
  return STEPS.find((step) => step * px >= minPx) ?? STEPS[STEPS.length - 1] ?? 3600;
}

/** « 0:00 », « 2:30 », « 1:02:00 » : la bande parle en minutes, pas en images. */
export function bandLabel(seconds: number): string {
  const s = Math.round(seconds);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
}

/** Un plan de la bande d'images : la partie visible d'un clip vidéo ou image. */
export type Plan = {
  clip: string;
  media: string;
  start: number;
  end: number;
  /** Instant du média au début du plan (vitesse comprise). */
  mediaAt: (seconds: number) => number;
};

function mediaTime(clip: Clip): (seconds: number) => number {
  const start = flicksToSeconds(clip.timeline_start);
  const sourceIn = flicksToSeconds(clip.source_in);
  const retimed = isRetimed(clip);
  return (seconds) => (retimed ? sourceTimeAt(clip, seconds - start) : sourceIn + seconds - start);
}

/**
 * Plans de la bande d'images : ce qu'on VOIT à chaque instant, une seule rangée. Les clips des
 * pistes vidéo (médias image ou vidéo, actifs, pistes affichées) sont posés de la piste du bas à
 * celle du haut : un plan du dessus recouvre celui du dessous. Plans dans l'ordre du temps.
 */
export function filmstrip(sequence: Sequence | null, visual: (media: string) => boolean): Plan[] {
  let plans: Plan[] = [];
  const tracks = (sequence?.tracks ?? []).filter((t) => t.kind === "video" && !t.muted);
  for (const track of [...tracks].reverse()) {
    for (const clip of track.clips) {
      if (clip.source.type !== "media" || !clip.enabled || !visual(clip.source.id)) continue;
      const start = flicksToSeconds(clip.timeline_start);
      const end = flicksToSeconds(clip.timeline_start + clip.duration);
      const next: Plan[] = [];
      for (const plan of plans) {
        if (plan.end <= start || plan.start >= end) next.push(plan);
        else {
          if (plan.start < start) next.push({ ...plan, end: start });
          if (plan.end > end) next.push({ ...plan, start: end });
        }
      }
      next.push({ clip: clip.id, media: clip.source.id, start, end, mediaAt: mediaTime(clip) });
      plans = next;
    }
  }
  return plans.filter((p) => p.end - p.start > 1e-6).sort((a, b) => a.start - b.start);
}

/** Une pastille de la rangée des titres. */
export type Pill = { clip: Clip; start: number; end: number };

/**
 * Titres et graphiques (textes, formes, groupes) des pistes vidéo, posés à la racine : les
 * enfants d'un groupe ou d'un nul vivent dans leur parent, pas dans la bande.
 */
export function titlePills(sequence: Sequence | null): Pill[] {
  const pills: Pill[] = [];
  for (const track of sequence?.tracks ?? []) {
    // Les sous-titres (0.6.3) sont trop nombreux pour des pastilles : ils vivent en mode Pistes.
    if (track.kind !== "video" || track.role === "captions") continue;
    for (const clip of track.clips) {
      const type = clip.source.type;
      if (type !== "text" && type !== "shape" && type !== "group") continue;
      if (!clip.enabled || clip.props.parent) continue;
      pills.push({
        clip,
        start: flicksToSeconds(clip.timeline_start),
        end: flicksToSeconds(clip.timeline_start + clip.duration),
      });
    }
  }
  return pills.sort((a, b) => a.start - b.start);
}

/** Un morceau de la voix : un clip de la première piste audio non vide. */
export type VoicePart = {
  clip: string;
  media: string;
  stream: number;
  start: number;
  end: number;
  mediaAt: (seconds: number) => number;
};

/** La voix : la première piste audio qui a des clips (A1 d'un podcast ou d'un plateau). */
export function voiceParts(sequence: Sequence | null): VoicePart[] {
  const track = sequence?.tracks.find((t) => t.kind === "audio" && t.clips.length > 0);
  const parts: VoicePart[] = [];
  for (const clip of track?.clips ?? []) {
    if (clip.source.type !== "media" || !clip.enabled) continue;
    parts.push({
      clip: clip.id,
      media: clip.source.id,
      stream: clip.audio_stream ?? 0,
      start: flicksToSeconds(clip.timeline_start),
      end: flicksToSeconds(clip.timeline_start + clip.duration),
      mediaAt: mediaTime(clip),
    });
  }
  return parts;
}

/** Place d'une pastille : à son début, assez large pour son nom (≤ 180 px) même si le titre est court. */
export type PillRect = { clip: string; label: string; x: number; w: number };

export function pillRects(
  pills: readonly Pill[],
  duration: number,
  width: number,
  label: (clip: Clip) => string,
  measure: (text: string) => number,
): PillRect[] {
  return pills.map((pill) => {
    const x = bandX(pill.start, duration, width);
    const span = bandX(pill.end, duration, width) - x;
    const text = label(pill.clip);
    const w = Math.max(span, Math.min(180, measure(text) + 20), 20);
    return { clip: pill.clip.id, label: text, x, w: Math.min(w, width - BAND_PAD - x) };
  });
}

/** Ce qui est sous le pointeur : une pastille ou un plan (sinon la règle, l'onde, le vide). */
export function bandHit(
  x: number,
  y: number,
  layout: BandLayout,
  plans: readonly Plan[],
  pills: readonly PillRect[],
  duration: number,
  width: number,
): string | null {
  const inside = (lane: Lane) => y >= lane.y && y < lane.y + lane.h;
  if (inside(layout.pills)) {
    // La dernière posée est dessinée au-dessus.
    for (let i = pills.length - 1; i >= 0; i--) {
      const pill = pills[i];
      if (pill && x >= pill.x && x < pill.x + pill.w) return pill.clip;
    }
    return null;
  }
  const t = bandTime(x, duration, width);
  if (inside(layout.strip)) return plans.find((p) => t >= p.start && t < p.end)?.clip ?? null;
  return null;
}
