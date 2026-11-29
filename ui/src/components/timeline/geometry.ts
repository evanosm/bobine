import type {
  Clip,
  Marker,
  MarkerAnchor,
  PropPath,
  Rational,
  Sequence,
  Track,
} from "../../bindings";
import { ANIMATABLE, animatedProps, keysOf } from "../../project/animation";
import { propKey } from "../../project/props";
import { flicksToSeconds } from "../../time";
import {
  type Folders,
  folderChain,
  folderMinis,
  hiddenTracks,
  type MiniBar,
  type Minis,
} from "./folders";

/**
 * Géométrie de la timeline, sans DOM : pistes → lignes, temps ↔ pixels, hit-test,
 * magnétisme. Tout est en pixels CSS. Testé dans `geometry.test.ts`.
 */

export const RULER_HEIGHT = 28;
/** En-têtes compacts (refonte, lot 3) : trait de couleur et nom, contrôles au survol. */
export const HEADER_WIDTH = 148;
export const DEFAULT_TRACK_HEIGHT = { video: 60, audio: 36 } as const;
export const MIN_TRACK_HEIGHT = 28;
export const MAX_TRACK_HEIGHT = 160;
/** Hauteur « grande » proposée dans le menu d'une piste : keyframes et courbes visibles. */
export const TALL_TRACK_HEIGHT = 96;

/**
 * Détail d'un clip selon la hauteur de sa piste (refonte, lot 3) : petite = son nom ;
 * moyenne = vignettes, forme d'onde ou mots ; grande = en plus les keyframes et la ligne de
 * volume (ou d'opacité). Les gestes suivent : la ligne de volume ne se prend qu'en grand.
 */
export type ClipDetail = "name" | "content" | "full";
export const DETAIL_CONTENT_HEIGHT = 32;
export const DETAIL_FULL_HEIGHT = 80;

export function clipDetail(trackHeight: number): ClipDetail {
  if (trackHeight >= DETAIL_FULL_HEIGHT) return "full";
  return trackHeight >= DETAIL_CONTENT_HEIGHT ? "content" : "name";
}
/** Zone de prise d'un bord de clip (trim), en pixels (V0 : 8 à 12 px). */
export const EDGE_GRAB = 10;
/** Avec l'outil Sélection, pile sur une coupe entre deux clips collés : le roll (audit P2-3). */
export const ROLL_GRAB = 3;
/** Distance d'attraction du magnétisme, en pixels. */
export const SNAP_DISTANCE = 8;
export const MIN_PX_PER_SECOND = 1;
export const MAX_PX_PER_SECOND = 3000;

export type View = {
  /** Zoom horizontal. */
  pxPerSecond: number;
  /** Instant affiché au bord gauche, en secondes. */
  scrollX: number;
  /** Défilement vertical des pistes, en pixels. */
  scrollY: number;
};

/** Hauteur d'une ligne de propriété animée sous une piste (V5). */
export const LANE_HEIGHT = 22;

/**
 * Une piste à l'écran. `top` est relatif au haut de la zone des pistes, sans défilement.
 * `height` est la zone des clips ; les lignes des propriétés animées des clips dépliés (V5,
 * `lanes`) suivent dessous, `LANE_HEIGHT` chacune.
 */
export type Row = {
  track: Track;
  top: number;
  height: number;
  lanes: PropPath[];
  /** Dossiers de groupes (`folders.ts`) : niveau d'indentation de la piste, 0 hors dossier. */
  depth?: number;
  /** Piste tête d'un dossier : ouvert ou replié. */
  folder?: "open" | "closed";
  /** Dossier replié : les clips de ses pistes cachées, en mini-barres dans le clip du groupe. */
  minis?: Minis;
};

/** Hauteur totale d'une piste, lignes de propriétés comprises. */
export function rowSpan(row: Row): number {
  return row.height + row.lanes.length * LANE_HEIGHT;
}

/** Vidéo, puis audio (knowledge/04), chacune dans l'ordre
 * du modèle. */
export function layoutRows(
  sequence: Sequence | null,
  heights: Record<string, number>,
  expanded: ReadonlySet<string> = new Set(),
  folders: { folders: Folders; open: ReadonlySet<string> } | null = null,
): Row[] {
  if (!sequence) return [];
  // Dossiers de groupes repliés : leurs pistes n'ont pas de ligne.
  const hidden = folders ? hiddenTracks(folders.folders, folders.open) : new Set<string>();
  const ordered = [
    ...sequence.tracks.filter((t) => t.kind === "video"),
    ...sequence.tracks.filter((t) => t.kind === "audio"),
  ].filter((t) => !hidden.has(t.id));
  let top = 0;
  return ordered.map((track) => {
    const height = heights[track.id] ?? DEFAULT_TRACK_HEIGHT[track.kind];
    // Lignes : les propriétés animées d'au moins un clip déplié de la piste.
    // Une ligne par propriété (`propKey` : un paramètre d'effet est un objet, jamais comparé par
    // référence), celles de base d'abord, puis effets, animateurs, formes… dans l'ordre du clip.
    const animated = new Map<string, PropPath>();
    for (const clip of track.clips.filter((c) => expanded.has(c.id))) {
      for (const prop of animatedProps(clip)) animated.set(propKey(prop), prop);
    }
    const base = ANIMATABLE.filter((prop) => animated.has(propKey(prop)));
    const baseKeys = new Set(ANIMATABLE.map(propKey));
    const rest = [...animated.values()].filter((prop) => !baseKeys.has(propKey(prop)));
    const lanes = [...base, ...rest];
    const row: Row = { track, top, height, lanes };
    if (folders) {
      const depth = folderChain(folders.folders, track.id).length;
      if (depth > 0) row.depth = depth;
      if (folders.folders.heads.has(track.id)) {
        const open = folders.open.has(track.id);
        row.folder = open ? "open" : "closed";
        if (!open) row.minis = folderMinis(sequence, folders.folders, track.id);
      }
    }
    top += rowSpan(row);
    return row;
  });
}

export function rowsHeight(rows: Row[]): number {
  const last = rows.at(-1);
  return last ? last.top + rowSpan(last) : 0;
}

export function timeToX(seconds: number, view: View): number {
  return (seconds - view.scrollX) * view.pxPerSecond;
}

export function xToTime(x: number, view: View): number {
  return x / view.pxPerSecond + view.scrollX;
}

/** Ligne sous l'ordonnée `y` (relative à la zone des pistes, défilement compris). */
export function rowAt(rows: Row[], y: number): Row | null {
  return rows.find((r) => y >= r.top && y < r.top + r.height) ?? null;
}

export const clipStart = (c: Clip) => flicksToSeconds(c.timeline_start);
export const clipEnd = (c: Clip) => flicksToSeconds(c.timeline_start + c.duration);

export type Hit = { clip: Clip; row: Row; zone: "body" | "start" | "end" };

/**
 * Clip (et partie du clip) sous le point (x, y). La zone d'un bord est DANS le clip, sur
 * `EDGE_GRAB` px au plus et un quart de sa largeur (un plan court se rogne sans zoomer, son
 * centre reste le corps). Elle ne déborde au dehors, d'une demi-zone, que si la place voisine
 * est libre : un rectangle de sélection peut partir juste à côté d'un plan (audit timeline-20).
 */
export function hitClip(rows: Row[], view: View, x: number, y: number): Hit | null {
  const row = rowAt(rows, y);
  if (!row) return null;
  const t = xToTime(x, view);
  const px = view.pxPerSecond;
  const clips = row.track.clips;
  // Les bords d'abord : entre deux clips collés, on prend celui dont le bord est le plus près.
  let best: Hit | null = null;
  let bestDistance = Number.POSITIVE_INFINITY;
  for (let i = 0; i < clips.length; i++) {
    const clip = clips[i];
    if (!clip) continue;
    const start = clipStart(clip);
    const end = clipEnd(clip);
    const previous = clips[i - 1];
    const next = clips[i + 1];
    const gapBefore = previous ? (start - clipEnd(previous)) * px : Number.POSITIVE_INFINITY;
    const gapAfter = next ? (clipStart(next) - end) * px : Number.POSITIVE_INFINITY;
    const outerBefore = gapBefore >= EDGE_GRAB ? EDGE_GRAB / 2 / px : 0;
    const outerAfter = gapAfter >= EDGE_GRAB ? EDGE_GRAB / 2 / px : 0;
    if (t < start - outerBefore || t > end + outerAfter) continue;
    const inner = Math.min(EDGE_GRAB, ((end - start) * px) / 4) / px;
    const dStart = Math.abs(t - start);
    const dEnd = Math.abs(t - end);
    // À égalité (deux clips collés), le côté où se trouve le pointeur l'emporte.
    if (t <= start + inner && (dStart < bestDistance || (dStart === bestDistance && t >= start))) {
      best = { clip, row, zone: "start" };
      bestDistance = dStart;
    }
    if (t >= end - inner && dEnd < bestDistance) {
      best = { clip, row, zone: "end" };
      bestDistance = dEnd;
    }
    if (!best && t >= start && t < end) best = { clip, row, zone: "body" };
  }
  return best;
}

/** Point de montage entre deux clips collés sur une ligne (outil Roll). */
export function editPointAt(
  row: Row,
  view: View,
  x: number,
  grabPx = EDGE_GRAB,
): { left: Clip; right: Clip } | null {
  const t = xToTime(x, view);
  const grab = grabPx / view.pxPerSecond;
  const clips = row.track.clips;
  for (let i = 0; i + 1 < clips.length; i++) {
    const left = clips[i];
    const right = clips[i + 1];
    if (!left || !right) continue;
    if (left.timeline_start + left.duration !== right.timeline_start) continue;
    if (Math.abs(clipEnd(left) - t) <= grab) return { left, right };
  }
  return null;
}

/** Tous les points de montage (débuts et fins de clips), triés, sans doublon. */
export function editPoints(sequence: Sequence | null): number[] {
  if (!sequence) return [];
  const points = new Set<number>();
  for (const track of sequence.tracks) {
    for (const clip of track.clips) {
      points.add(clipStart(clip));
      points.add(clipEnd(clip));
    }
  }
  return [...points].sort((a, b) => a - b);
}

/** À quoi tient un marqueur : la règle (par défaut) ou un clip. */
export function markerAnchor(marker: Marker): MarkerAnchor {
  return marker.anchor ?? { kind: "sequence" };
}

/** Le clip auquel tient un marqueur, `null` pour un marqueur de règle. */
export function markerClip(marker: Marker): string | null {
  const anchor = markerAnchor(marker);
  return anchor.kind === "clip" ? anchor.clip : null;
}

/** Instants (s) des marqueurs attachés à ces clips : ils bougent avec eux pendant un glisser. */
export function clipMarkerTimes(sequence: Sequence, clips: ReadonlySet<string>): number[] {
  return sequence.markers.flatMap((m) => {
    const clip = markerClip(m);
    return clip && clips.has(clip) ? [flicksToSeconds(m.time)] : [];
  });
}

/** Centre de la pastille d'un marqueur de clip, à tant de px du bas du clip (loin du nom et des fondus). */
export const CUE_INSET = 8;
/** Hauteur de la zone de saisie d'un marqueur de clip, en bas de la piste. */
export const LANE_MARKER_GRAB = 14;

/**
 * Marqueur de clip sous le point, saisi par sa pastille en bas de la piste (`y` dans l'espace
 * des pistes, comme `hitClip`).
 */
export function laneMarkerAt(
  sequence: Sequence | null,
  rows: Row[],
  view: View,
  x: number,
  y: number,
): Marker | null {
  if (!sequence) return null;
  const row = rowAt(rows, y);
  if (!row || row.top + row.height - y > LANE_MARKER_GRAB) return null;
  const clips = new Set(row.track.clips.map((c) => c.id));
  return (
    sequence.markers.find((m) => {
      const clip = markerClip(m);
      return (
        clip !== null &&
        clips.has(clip) &&
        Math.abs(timeToX(flicksToSeconds(m.time), view) - x) <= 6
      );
    }) ?? null
  );
}

/**
 * Cibles du magnétisme : début, tête de lecture, bords des clips, marqueurs (de règle
 * et de clip). `exclude` retire des clips (et les marqueurs qu'ils portent) ou des marqueurs.
 */
export function snapTargets(
  sequence: Sequence | null,
  playhead: number,
  exclude: ReadonlySet<string>,
): number[] {
  const targets = [0, playhead];
  if (!sequence) return targets;
  for (const track of sequence.tracks) {
    for (const clip of track.clips) {
      if (exclude.has(clip.id)) continue;
      targets.push(clipStart(clip), clipEnd(clip));
    }
  }
  for (const marker of sequence.markers) {
    const clip = markerClip(marker);
    if (exclude.has(marker.id) || (clip && exclude.has(clip))) continue;
    targets.push(flicksToSeconds(marker.time));
    if (marker.duration > 0) targets.push(flicksToSeconds(marker.time + marker.duration));
  }
  return targets;
}

/**
 * Attire `times` (un ou plusieurs bords qui bougent ensemble) vers la cible la plus proche.
 * Renvoie le décalage à appliquer et la cible touchée, ou `null` hors de portée.
 */
export function snapOffset(
  times: number[],
  targets: number[],
  view: View,
): { offset: number; target: number } | null {
  const reach = SNAP_DISTANCE / view.pxPerSecond;
  let best: { offset: number; target: number } | null = null;
  for (const time of times) {
    for (const target of targets) {
      const offset = target - time;
      if (Math.abs(offset) <= reach && (!best || Math.abs(offset) < Math.abs(best.offset))) {
        best = { offset, target };
      }
    }
  }
  return best;
}

/** Zoom autour d'un point (le temps sous `anchorX` ne bouge pas). */
export function zoomAround(view: View, factor: number, anchorX: number): View {
  const pxPerSecond = Math.min(
    MAX_PX_PER_SECOND,
    Math.max(MIN_PX_PER_SECOND, view.pxPerSecond * factor),
  );
  const anchorTime = xToTime(anchorX, view);
  return { ...view, pxPerSecond, scrollX: Math.max(0, anchorTime - anchorX / pxPerSecond) };
}

/**
 * Point fixe du zoom (V0) : la tête de lecture si elle est visible, sinon le milieu de la zone.
 * Zoomer garde ainsi sous les yeux l'endroit où l'on travaille.
 */
export function zoomAnchor(view: View, playheadSeconds: number, width: number): number {
  const x = timeToX(playheadSeconds, view);
  return x >= 0 && x <= width ? x : width / 2;
}

/** Zoom qui fait tenir `duration` secondes dans `width` pixels (Shift+Z). */
export function fitView(view: View, duration: number, width: number): View {
  const span = Math.max(duration, 5) * 1.05;
  const pxPerSecond = Math.min(MAX_PX_PER_SECOND, Math.max(MIN_PX_PER_SECOND, width / span));
  return { ...view, pxPerSecond, scrollX: 0 };
}

/** Pas de graduation de la règle : le plus petit qui laisse au moins `minPx` entre deux. */
export function rulerStep(pxPerSecond: number, frameDuration: number, minPx = 90): number {
  const steps = [
    frameDuration,
    frameDuration * 2,
    frameDuration * 5,
    frameDuration * 10,
    0.5,
    1,
    2,
    5,
    10,
    15,
    30,
    60,
    120,
    300,
    600,
    1800,
    3600,
  ];
  return steps.find((s) => s * pxPerSecond >= minPx) ?? 3600;
}

// ---------------------------------------------------------------------------------------
// V4 : fondus, ligne de volume, transitions
// ---------------------------------------------------------------------------------------

/** Plage de la ligne de volume d'un clip audio (dB) : en bas −40, en haut +12. */
export const VOLUME_RANGE = { min: -40, max: 12 } as const;

/** Ordonnée de la ligne de volume pour `db` dans un clip dessiné en (`y`, `h`). */
export function volumeToY(db: number, y: number, h: number): number {
  const k = (db - VOLUME_RANGE.min) / (VOLUME_RANGE.max - VOLUME_RANGE.min);
  return y + 2 + (1 - Math.min(1, Math.max(0, k))) * (h - 4);
}

/** Décibels par pixel quand on glisse la ligne de volume d'un clip haut de `h` pixels. */
export function dbPerPixel(h: number): number {
  return (VOLUME_RANGE.max - VOLUME_RANGE.min) / Math.max(1, h - 4);
}

/** Plage (secondes) d'une transition sur sa piste : centrée sur la coupe. */
export function transitionSpan(
  track: Track,
  transition: { to: string; duration: number },
): { start: number; end: number; cut: number } | null {
  const to = track.clips.find((c) => c.id === transition.to);
  if (!to) return null;
  const cut = clipStart(to);
  const total = flicksToSeconds(transition.duration);
  const lead = flicksToSeconds(Math.floor(transition.duration / 2));
  return { start: cut - lead, end: cut - lead + total, cut };
}

/** Transition sous le point (bande du milieu de la piste). */
export function hitTransition(
  rows: Row[],
  view: View,
  x: number,
  y: number,
): { id: string; row: Row } | null {
  const row = rowAt(rows, y);
  if (!row) return null;
  const local = y - row.top;
  if (local < row.height * 0.25 || local > row.height * 0.75) return null;
  const t = xToTime(x, view);
  for (const transition of row.track.transitions ?? []) {
    const span = transitionSpan(row.track, transition);
    if (!span) continue;
    // Au moins 8 px de prise, même pour une transition très courte.
    const pad = Math.max(0, (8 / view.pxPerSecond - (span.end - span.start)) / 2);
    if (t >= span.start - pad && t <= span.end + pad) return { id: transition.id, row };
  }
  return null;
}

/** Zone de prise d'un bord de transition, en pixels de part et d'autre du bord dessiné. */
export const TRANSITION_EDGE_GRAB = 5;

/**
 * Bord d'une transition sous le point (US-3.8) : le glisser règle sa durée. Une transition
 * étroite (< 24 px) ne se prend par ses bords que de l'extérieur, pour que son corps reste
 * cliquable. Les bords suivent le dessin (`drawTransitions`, 8 px au moins).
 */
export function hitTransitionEdge(
  rows: Row[],
  view: View,
  x: number,
  y: number,
): { id: string; row: Row; edge: "start" | "end" } | null {
  const row = rowAt(rows, y);
  if (!row || row.track.locked) return null;
  const local = y - row.top;
  if (local < row.height * 0.25 || local > row.height * 0.75) return null;
  for (const transition of row.track.transitions ?? []) {
    const span = transitionSpan(row.track, transition);
    if (!span) continue;
    const x0 = timeToX(span.start, view);
    const x1 = Math.max(x0 + 8, timeToX(span.end, view));
    const inner = x1 - x0 >= 24 ? TRANSITION_EDGE_GRAB : 0;
    if (x >= x0 - TRANSITION_EDGE_GRAB && x <= x0 + inner)
      return { id: transition.id, row, edge: "start" };
    if (x >= x1 - inner && x <= x1 + TRANSITION_EDGE_GRAB)
      return { id: transition.id, row, edge: "end" };
  }
  return null;
}

/**
 * Durée la plus longue qu'une transition peut DESSINER sur ses deux clips (secondes) : centrée
 * sur la coupe, chaque moitié reste dans son clip, moins ce que l'autre transition du clip y
 * prend déjà. Le moteur peut la raccourcir encore (`make_room` garde à chaque clip sa part).
 */
export function transitionMaxSeconds(
  track: Track,
  transition: { id: string; from: string; to: string },
): number {
  const from = track.clips.find((c) => c.id === transition.from);
  const to = track.clips.find((c) => c.id === transition.to);
  if (!from || !to) return 0;
  const others = (track.transitions ?? []).filter((x) => x.id !== transition.id);
  // L'autre transition d'un clip prend la fin de sa moitié côté coupe (moitié de sa durée).
  const takenFrom = others
    .filter((x) => x.to === from.id)
    .reduce((sum, x) => sum + flicksToSeconds(x.duration) / 2, 0);
  const takenTo = others
    .filter((x) => x.from === to.id)
    .reduce((sum, x) => sum + flicksToSeconds(x.duration) / 2, 0);
  const room = Math.min(
    flicksToSeconds(from.duration) - takenFrom,
    flicksToSeconds(to.duration) - takenTo,
  );
  return Math.max(0, 2 * room);
}

/**
 * Durée d'une transition dont on tient le bord `edge` à l'instant `t` (secondes) : centrée sur
 * la coupe, elle vaut deux fois la distance du bord à la coupe. Nombre entier d'images, entre
 * une image et `max` (arrondi vers le bas pour ne pas dépasser).
 */
export function transitionDurationAt(
  cut: number,
  edge: "start" | "end",
  t: number,
  fps: Rational,
  max: number,
): number {
  const frame = fps.den / fps.num;
  const wanted = 2 * (edge === "end" ? t - cut : cut - t);
  const frames = Math.round(wanted / frame);
  const maxFrames = Math.floor(max / frame + 1e-9);
  return Math.max(1, Math.min(maxFrames, frames)) * frame;
}

/** Poignée de fondu (coins supérieurs) sous le point. */
export function hitFadeHandle(
  rows: Row[],
  view: View,
  x: number,
  y: number,
): { clip: Clip; row: Row; edge: "in" | "out" } | null {
  const row = rowAt(rows, y);
  if (!row) return null;
  if (y - row.top > 14) return null;
  for (const clip of row.track.clips) {
    const x0 = timeToX(clipStart(clip), view);
    const x1 = timeToX(clipEnd(clip), view);
    if (x1 - x0 <= 24 || x < x0 - 6 || x > x1 + 6) continue;
    const fadeIn = clip.props.fade_in ? flicksToSeconds(clip.props.fade_in.duration) : 0;
    const fadeOut = clip.props.fade_out ? flicksToSeconds(clip.props.fade_out.duration) : 0;
    const hin = x0 + Math.max(4, fadeIn * view.pxPerSecond);
    const hout = x1 - Math.max(4, fadeOut * view.pxPerSecond);
    if (Math.abs(x - hin) <= 6) return { clip, row, edge: "in" };
    if (Math.abs(x - hout) <= 6) return { clip, row, edge: "out" };
  }
  return null;
}

/** Ligne de volume d'un clip audio sous le point (à 4 px près). Volume constant seulement
 * pour la position exacte ; un volume animé se prend sur sa valeur au point. */
export function hitVolumeLine(
  rows: Row[],
  view: View,
  x: number,
  y: number,
  valueAt: (clip: Clip, local: number) => number,
): { clip: Clip; row: Row; local: number; db: number } | null {
  const row = rowAt(rows, y);
  if (row?.track.kind !== "audio" || clipDetail(row.height) !== "full") return null;
  const t = xToTime(x, view);
  const clip = row.track.clips.find((c) => t >= clipStart(c) && t < clipEnd(c));
  if (!clip) return null;
  const local = t - clipStart(clip);
  const db = valueAt(clip, local);
  const top = row.top + 2;
  const h = row.height - 5;
  return Math.abs(volumeToY(db, top, h) - y) <= 4 ? { clip, row, local, db } : null;
}

/** Coupe d'une piste près du point (pour poser une transition glissée), à 30 px près. */
export function cutNear(
  rows: Row[],
  view: View,
  x: number,
  y: number,
): { row: Row; left: Clip; right: Clip; at: number } | null {
  const row = rowAt(rows, y);
  if (!row || row.track.locked) return null;
  const t = xToTime(x, view);
  let best: { row: Row; left: Clip; right: Clip; at: number } | null = null;
  const clips = row.track.clips;
  for (let i = 0; i + 1 < clips.length; i++) {
    const left = clips[i];
    const right = clips[i + 1];
    if (!left || !right || left.timeline_start + left.duration !== right.timeline_start) continue;
    const at = clipStart(right);
    if (Math.abs(at - t) * view.pxPerSecond > 30) continue;
    if (!best || Math.abs(at - t) < Math.abs(best.at - t)) best = { row, left, right, at };
  }
  return best;
}

// ---------------------------------------------------------------------------------------
// V5 : keyframes (chevron du clip, lignes de propriétés)
// ---------------------------------------------------------------------------------------

/** Distance de prise d'une keyframe, en pixels. */
export const KEY_GRAB = 6;
/** Chevron du clip : carré de 16 px dans le coin supérieur droit. */
export const CHEVRON_SIZE = 16;
/** Largeur minimale d'un clip pour montrer son chevron. */
export const CHEVRON_MIN_WIDTH = 48;

/** Ligne de propriété sous le point (`top` : haut de la ligne, zone des pistes). */
export function laneAt(rows: Row[], y: number): { row: Row; prop: PropPath; top: number } | null {
  for (const row of rows) {
    const start = row.top + row.height;
    if (y < start || y >= start + row.lanes.length * LANE_HEIGHT) continue;
    const index = Math.floor((y - start) / LANE_HEIGHT);
    const prop = row.lanes[index];
    return prop ? { row, prop, top: start + index * LANE_HEIGHT } : null;
  }
  return null;
}

/** Une keyframe à l'écran : son clip, sa propriété, son instant (flicks, relatif au clip). */
export type KeyAt = { clip: Clip; prop: PropPath; time: number };

/**
 * Dans une ligne de propriété : la keyframe sous le point (à `KEY_GRAB` px), sinon le segment
 * entre deux keyframes (désigné par la keyframe de gauche, qui porte son easing), sinon rien.
 */
export function hitLane(
  rows: Row[],
  view: View,
  x: number,
  y: number,
  expanded: ReadonlySet<string>,
): {
  lane: { row: Row; prop: PropPath; top: number };
  key: KeyAt | null;
  segment: KeyAt | null;
} | null {
  const lane = laneAt(rows, y);
  if (!lane) return null;
  const t = xToTime(x, view);
  let key: KeyAt | null = null;
  let best = KEY_GRAB / view.pxPerSecond;
  let segment: KeyAt | null = null;
  for (const clip of lane.row.track.clips) {
    if (!expanded.has(clip.id)) continue;
    const start = clipStart(clip);
    const keys = keysOf(clip, lane.prop).filter((k) => k.time >= 0 && k.time <= clip.duration);
    keys.forEach((k, i) => {
      const at = start + flicksToSeconds(k.time);
      const d = Math.abs(at - t);
      if (d <= best) {
        best = d;
        key = { clip, prop: lane.prop, time: k.time };
      }
      const next = keys[i + 1];
      if (next && t > at && t < start + flicksToSeconds(next.time)) {
        segment = { clip, prop: lane.prop, time: k.time };
      }
    });
  }
  return { lane, key, segment: key ? null : segment };
}

/** Chevron d'un clip animé sous le point (déplier ses lignes). */
export function hitChevron(rows: Row[], view: View, x: number, y: number): Clip | null {
  const row = rowAt(rows, y);
  if (!row || y - row.top > CHEVRON_SIZE + 4 || clipDetail(row.height) === "name") return null;
  for (const clip of row.track.clips) {
    const x1 = timeToX(clipEnd(clip), view);
    const x0 = timeToX(clipStart(clip), view);
    if (x1 - x0 < CHEVRON_MIN_WIDTH || animatedProps(clip).length === 0) continue;
    if (x >= x1 - CHEVRON_SIZE - 3 && x <= x1 - 3) return clip;
  }
  return null;
}

/** Keyframes des clips dépliés dans un rectangle (sélection au rectangle, zone des pistes). */
export function keysInRect(
  rows: Row[],
  view: View,
  rect: { x0: number; y0: number; x1: number; y1: number },
  expanded: ReadonlySet<string>,
): KeyAt[] {
  const [t0, t1] = [xToTime(rect.x0, view), xToTime(rect.x1, view)];
  const found: KeyAt[] = [];
  for (const row of rows) {
    row.lanes.forEach((prop, index) => {
      const top = row.top + row.height + index * LANE_HEIGHT;
      const mid = top + LANE_HEIGHT / 2;
      if (mid < rect.y0 || mid > rect.y1) return;
      for (const clip of row.track.clips) {
        if (!expanded.has(clip.id)) continue;
        for (const k of keysOf(clip, prop)) {
          const at = clipStart(clip) + flicksToSeconds(k.time);
          if (at >= t0 && at <= t1 && k.time >= 0 && k.time <= clip.duration)
            found.push({ clip, prop, time: k.time });
        }
      }
    });
  }
  return found;
}

/** Largeur (px) de la bande, à chaque bord, où glisser la tête de lecture fait défiler la vue. */
export const EDGE_SCROLL_ZONE = 40;
const EDGE_SCROLL_MAX = 24;

/**
 * Défilement (px par image, signé) quand on glisse la tête de lecture à `x` dans une zone
 * large de `width` : nul au centre, de plus en plus rapide vers le bord et au-delà.
 */
export function edgeScrollSpeed(x: number, width: number): number {
  if (width <= EDGE_SCROLL_ZONE * 2) return 0;
  let depth = 0;
  if (x < EDGE_SCROLL_ZONE) depth = x - EDGE_SCROLL_ZONE;
  else if (x > width - EDGE_SCROLL_ZONE) depth = x - (width - EDGE_SCROLL_ZONE);
  return Math.max(-EDGE_SCROLL_MAX, Math.min(EDGE_SCROLL_MAX, depth * 0.4));
}

// ---------------------------------------------------------------------------------------
// Icône de groupe d'un enfant (0.6-G)
// ---------------------------------------------------------------------------------------

/** Côté de l'icône de groupe (pile) en bas à gauche d'un enfant de groupe. */
export const GROUP_ICON_SIZE = 14;
const GROUP_ICON_INSET = 5;
/** Hauteur de clip (piste − 5 px) sous laquelle l'icône n'a pas la place. */
const GROUP_ICON_MIN_HEIGHT = 30;

/** Le groupe parent d'un clip (`props.parent` qui désigne un clip groupe), sinon `null`. */
export function parentGroup(rows: Row[], clip: Clip): Clip | null {
  const parent = clip.props.parent;
  if (!parent) return null;
  for (const row of rows) {
    const found = row.track.clips.find((c) => c.id === parent);
    if (found) return found.source.type === "group" ? found : null;
  }
  return null;
}

/**
 * Carré de l'icône de groupe d'un clip, en coordonnées de la zone des pistes (comme `hitClip`) :
 * en bas à gauche du clip, `null` si le clip est trop étroit ou trop bas pour la montrer.
 */
export function groupIconRect(
  row: Row,
  clip: Clip,
  view: View,
): { x: number; y: number; size: number } | null {
  const x0 = timeToX(clipStart(clip), view);
  const x1 = timeToX(clipEnd(clip), view);
  const h = row.height - 5;
  if (x1 - x0 < GROUP_ICON_SIZE + 2 * GROUP_ICON_INSET + 8 || h < GROUP_ICON_MIN_HEIGHT)
    return null;
  return {
    x: x0 + GROUP_ICON_INSET,
    y: row.top + 2 + h - GROUP_ICON_SIZE - GROUP_ICON_INSET,
    size: GROUP_ICON_SIZE,
  };
}

/** Icône de groupe sous le point : l'enfant et son groupe (un clic sélectionne le groupe). */
export function hitGroupIcon(
  rows: Row[],
  view: View,
  x: number,
  y: number,
): { clip: Clip; group: Clip } | null {
  const row = rowAt(rows, y);
  if (!row) return null;
  for (const clip of row.track.clips) {
    const rect = groupIconRect(row, clip, view);
    if (!rect) continue;
    // Deux pixels de marge : la cible reste attrapable sans viser au pixel.
    const inside =
      x >= rect.x - 2 &&
      x <= rect.x + rect.size + 2 &&
      y >= rect.y - 2 &&
      y <= rect.y + rect.size + 2;
    if (!inside) continue;
    const group = parentGroup(rows, clip);
    if (group) return { clip, group };
  }
  return null;
}

/** Dossier replié (0.6.1) : hauteur gardée en haut du clip du groupe pour son nom. */
const MINI_LABEL_ROOM = 18;
/** Hauteur d'une mini-barre au plus (pixels). */
const MINI_MAX_HEIGHT = 8;

/**
 * Mini-barre d'un clip caché dans le clip de son groupe, sur la ligne d'un dossier replié, en
 * coordonnées de la zone des pistes (comme `hitClip`) : à l'instant exact du clip, bornée au
 * clip du groupe, une rangée par piste cachée sous la place du nom. `null` hors du groupe.
 */
export function miniBarRect(
  row: Row,
  group: Clip,
  bar: MiniBar,
  view: View,
): { x: number; y: number; w: number; h: number } | null {
  const lanes = row.minis?.lanes ?? 0;
  if (lanes === 0 || !bar.groups.has(group.id)) return null;
  const g0 = timeToX(clipStart(group), view);
  const g1 = timeToX(clipEnd(group), view);
  const x0 = Math.max(g0, timeToX(clipStart(bar.clip), view));
  const x1 = Math.min(g1, timeToX(clipEnd(bar.clip), view));
  if (x1 - x0 <= 0) return null;
  const top = row.top + 2;
  const h = row.height - 5;
  const areaTop = top + Math.min(MINI_LABEL_ROOM, h * 0.45);
  const areaBottom = top + h - 3;
  const pitch = Math.min(MINI_MAX_HEIGHT + 1, (areaBottom - areaTop) / lanes);
  // Rangées serrées en bas du clip, la première piste en haut (même ordre que dépliées).
  const y = areaBottom - (lanes - bar.lane) * pitch;
  return { x: x0, y, w: x1 - x0, h: Math.max(1, pitch - 1) };
}

/** Mini-barre sous le point (dossier replié) : le clip caché et son groupe, sinon `null`. */
export function hitMiniBar(
  rows: Row[],
  view: View,
  x: number,
  y: number,
): { clip: Clip; group: Clip } | null {
  const row = rowAt(rows, y);
  if (!row?.minis) return null;
  const t = xToTime(x, view);
  for (const group of row.track.clips) {
    if (group.source.type !== "group" || t < clipStart(group) || t >= clipEnd(group)) continue;
    // La dernière dessinée (au-dessus) d'abord ; une rangée fine s'attrape à 2 px près.
    for (let i = row.minis.bars.length - 1; i >= 0; i--) {
      const bar = row.minis.bars[i];
      const rect = bar ? miniBarRect(row, group, bar, view) : null;
      if (!bar || !rect) continue;
      const slack = Math.max(0, (4 - rect.h) / 2);
      if (
        x >= rect.x &&
        x <= rect.x + rect.w &&
        y >= rect.y - slack &&
        y <= rect.y + rect.h + slack
      )
        return { clip: bar.clip, group };
    }
  }
  return null;
}
