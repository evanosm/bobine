import type { Clip, Sequence } from "../../bindings";
import { material } from "../../project/clipTiming";
import { clipEnd, clipStart } from "./geometry";

/**
 * Bornes des gestes de la timeline (audit timeline-1 à 3), en secondes. Le fantôme s'arrête là
 * où le moteur s'arrêterait (`apply.rs` : chevauchement, bord du média, une image minimum) au
 * lieu de suivre la souris puis d'être refusé au relâchement. Fonctions PURES, testées.
 */

/** Durée du média d'un clip en secondes ; `null` = s'étire à volonté (image, texte, forme). */
export type MediaSeconds = (clip: Clip) => number | null;

const EPS = 1e-6;

function trackOf(seq: Sequence, id: string) {
  return seq.tracks.find((t) => t.clips.some((c) => c.id === id));
}

/** Place libre avant et après chacun des clips `ids` sur sa piste (le minimum sur le groupe). */
export function freeRoom(seq: Sequence, ids: readonly string[]): { before: number; after: number } {
  let before = Number.POSITIVE_INFINITY;
  let after = Number.POSITIVE_INFINITY;
  for (const id of ids) {
    const track = trackOf(seq, id);
    const clip = track?.clips.find((c) => c.id === id);
    if (!track || !clip) continue;
    const start = clipStart(clip);
    const end = clipEnd(clip);
    for (const other of track.clips) {
      if (ids.includes(other.id)) continue;
      if (clipStart(other) >= end - EPS) after = Math.min(after, clipStart(other) - end);
      if (clipEnd(other) <= start + EPS) before = Math.min(before, start - clipEnd(other));
    }
    before = Math.min(before, start);
  }
  return { before: Math.max(0, before), after: Math.max(0, after) };
}

/** Un clip déplacé et la piste où il tombe. */
export type Move = { clip: Clip; track: string };

/** Les clips déplacés de `delta` tombent-ils tous sur une place libre (et après 0) ? */
export function moveIsFree(seq: Sequence, moves: readonly Move[], delta: number): boolean {
  const moving = new Set(moves.map((m) => m.clip.id));
  return moves.every(({ clip, track }) => {
    const start = clipStart(clip) + delta;
    const end = clipEnd(clip) + delta;
    if (start < -EPS) return false;
    const target = seq.tracks.find((t) => t.id === track);
    if (!target) return false;
    return target.clips.every(
      (o) => moving.has(o.id) || clipEnd(o) <= start + EPS || clipStart(o) >= end - EPS,
    );
  });
}

/**
 * Décalage le plus proche de `wanted` où tous les clips tombent sur une place libre : le clip
 * vient se coller au voisin au lieu de le recouvrir. `null` : aucune place (glisser refusé).
 */
export function clampMove(seq: Sequence, moves: readonly Move[], wanted: number): number | null {
  if (moveIsFree(seq, moves, wanted)) return wanted;
  const moving = new Set(moves.map((m) => m.clip.id));
  const candidates: number[] = [];
  for (const { clip, track } of moves) {
    const target = seq.tracks.find((t) => t.id === track);
    for (const other of target?.clips ?? []) {
      if (moving.has(other.id)) continue;
      // Collé à gauche du voisin, ou collé à sa droite.
      candidates.push(clipStart(other) - clipEnd(clip), clipEnd(other) - clipStart(clip));
    }
    candidates.push(-clipStart(clip));
  }
  candidates.sort((a, b) => Math.abs(a - wanted) - Math.abs(b - wanted));
  return candidates.find((c) => moveIsFree(seq, moves, c)) ?? null;
}

/** Trim simple (sans ripple) : le bord s'arrête contre le voisin, pour tout le groupe lié. */
export function clampTrimToNeighbors(
  seq: Sequence,
  group: readonly string[],
  edge: "start" | "end",
  delta: number,
): number {
  const room = freeRoom(seq, group);
  return edge === "end" ? Math.min(delta, room.after) : Math.max(delta, -room.before);
}

/** Voisin collé (même piste, bord commun), comme `neighbor` dans `apply.rs`. */
export function adjacent(seq: Sequence, id: string, side: "before" | "after"): Clip | null {
  const track = trackOf(seq, id);
  const clip = track?.clips.find((c) => c.id === id);
  if (!track || !clip) return null;
  return (
    track.clips.find((o) =>
      side === "before"
        ? Math.abs(clipEnd(o) - clipStart(clip)) < EPS
        : Math.abs(clipStart(o) - clipEnd(clip)) < EPS,
    ) ?? null
  );
}

/** Roll : la coupe entre `left` et `right` bouge ; chacun garde une image et reste dans son média. */
export function clampRoll(
  left: Clip,
  right: Clip,
  delta: number,
  frame: number,
  media: MediaSeconds,
): number {
  const leftRoom = material(left, media(left));
  const rightRoom = material(right, media(right));
  const min = Math.max(-(clipEnd(left) - clipStart(left) - frame), -rightRoom.before);
  const max = Math.min(clipEnd(right) - clipStart(right) - frame, leftRoom.after);
  return Math.min(max, Math.max(min, delta));
}

/** Slip : autre passage du média, même place ; `delta` décale la source. */
export function clampSlip(clip: Clip, delta: number, media: MediaSeconds): number {
  const room = material(clip, media(clip));
  return Math.min(room.after, Math.max(-room.before, delta));
}

/**
 * Slide : le clip bouge, ses voisins collés s'allongent ou raccourcissent. Sans voisin d'un côté,
 * il ne peut avancer que dans la place libre.
 */
export function clampSlide(
  seq: Sequence,
  clip: Clip,
  delta: number,
  frame: number,
  media: MediaSeconds,
): number {
  const prev = adjacent(seq, clip.id, "before");
  const next = adjacent(seq, clip.id, "after");
  const free = freeRoom(seq, [clip.id]);
  let min = prev ? -(clipEnd(prev) - clipStart(prev) - frame) : -free.before;
  let max = next ? clipEnd(next) - clipStart(next) - frame : free.after;
  if (prev) max = Math.min(max, material(prev, media(prev)).after);
  if (next) min = Math.max(min, -material(next, media(next)).before);
  // La matière du clip lui-même ne change pas (il garde sa source).
  return Math.min(max, Math.max(min, delta));
}
