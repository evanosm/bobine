import type { Clip, Command_Deserialize, CopiedKeyframe, Project, Sequence } from "../bindings";
import { newId } from "../lib/store";
import { secondsToFlicks, snapToFrame } from "../time";
import { behaviorMotionAt } from "./behaviors";
import { freeVideoTrack } from "./graphics";
import { numberAt, type Point, vecAt } from "./motion";
import { activeSequence } from "./useProject";

/**
 * Objet nul et parenté (0.5), comme `crates/core/src/parenting.rs` : le repère d'un parent est
 * sa position, son échelle uniforme et sa rotation (ni `scale_xy` ni ancre), appliqué APRÈS
 * le placement propre de l'enfant. Un parent se lit à l'instant de la séquence, borné à sa
 * plage. Même formule des deux côtés, sinon les poignées du viewer mentent sur l'image.
 */
export type ParentFrame = { offset: Point; scale: number; rotation: number };

export const IDENTITY: ParentFrame = { offset: { x: 0, y: 0 }, scale: 1, rotation: 0 };

/** Profondeur maximale d'une chaîne de parents (`parenting::MAX_DEPTH`). */
export const MAX_DEPTH = 16;

const NO_SLOTS: ReadonlyMap<string, Point> = new Map();

/** Partie linéaire du repère (échelle et rotation, horaire avec y vers le bas). */
export function turn(frame: ParentFrame, v: Point): Point {
  const a = (frame.rotation * Math.PI) / 180;
  const cos = Math.cos(a);
  const sin = Math.sin(a);
  return {
    x: frame.scale * (cos * v.x - sin * v.y),
    y: frame.scale * (sin * v.x + cos * v.y),
  };
}

export function applyFrame(frame: ParentFrame, p: Point): Point {
  const v = turn(frame, p);
  return { x: v.x + frame.offset.x, y: v.y + frame.offset.y };
}

/** Un déplacement à l'écran (pixels de séquence) ramené dans le repère du parent. */
export function turnBack(frame: ParentFrame, v: Point): Point {
  const scale = Math.abs(frame.scale) < 1e-6 ? 1 : frame.scale;
  return turn({ offset: IDENTITY.offset, scale: 1 / scale, rotation: -frame.rotation }, v);
}

/** `first` puis `next` (`ParentFrame::then` ; pas nommé `then` : un module qui exporte `then` devient « thenable »). */
export function thenFrame(first: ParentFrame, next: ParentFrame): ParentFrame {
  return {
    offset: applyFrame(next, first.offset),
    scale: first.scale * next.scale,
    rotation: first.rotation + next.rotation,
  };
}

function findClip(sequence: Sequence, id: string): Clip | undefined {
  for (const track of sequence.tracks) {
    const found = track.clips.find((c) => c.id === id);
    if (found) return found;
  }
  return undefined;
}

/** Repère donné à `clip` par la chaîne de ses parents à `now` (flicks de la séquence). */
export function parentFrameAt(
  sequence: Sequence,
  clip: Clip,
  now: number,
  /** Places de l'autolayout (0.6-G, IPC `layout_boxes`) : un parent rangé est décalé de la sienne. */
  slots: ReadonlyMap<string, Point> = NO_SLOTS,
): ParentFrame {
  let frame = IDENTITY;
  let next = clip.props.parent ?? null;
  for (let depth = 0; depth < MAX_DEPTH && next; depth++) {
    const parent = findClip(sequence, next);
    if (!parent) break;
    const local = Math.min(Math.max(now - parent.timeline_start, 0), parent.duration);
    const t = parent.props.transform;
    // Comportements du parent compris (0.6-B), comme `ParentFrame::of_clip`.
    const extra = behaviorMotionAt(parent, local);
    const at = vecAt(t.position, local);
    frame = thenFrame(frame, {
      offset: {
        x: at.x + extra.dx + (slots.get(parent.id)?.x ?? 0),
        y: at.y + extra.dy + (slots.get(parent.id)?.y ?? 0),
      },
      scale: numberAt(t.scale, local) * extra.scale,
      rotation: numberAt(t.rotation, local) + extra.rotation,
    });
    next = parent.props.parent ?? null;
  }
  return frame;
}

/** Vrai si `ancestor` est dans la chaîne des parents de `clip` (ou est `clip`). */
function descendsFrom(sequence: Sequence, clip: Clip, ancestor: string): boolean {
  let current: string | null = clip.id;
  for (let depth = 0; depth <= MAX_DEPTH && current; depth++) {
    if (current === ancestor) return true;
    current = findClip(sequence, current)?.props.parent ?? null;
  }
  return false;
}

/**
 * Parents possibles de `clip` : nuls d'abord, puis les autres clips des pistes vidéo, sauf
 * lui-même et ses descendants (une boucle serait refusée par Rust).
 */
export function parentCandidates(sequence: Sequence, clip: Clip): Clip[] {
  const all = sequence.tracks
    .filter((t) => t.kind === "video")
    .flatMap((t) => t.clips)
    .filter((c) => c.id !== clip.id && !descendsFrom(sequence, c, clip.id));
  const nulls = all.filter((c) => c.source.type === "null");
  return [...nulls, ...all.filter((c) => c.source.type !== "null")];
}

/** Lier (ou délier avec `null`) des clips : l'image reste en place à `at` (flicks). */
export function parentCommands(
  clips: string[],
  parent: string | null,
  at: number | null,
): Command_Deserialize[] {
  if (clips.length === 0) return [];
  return parent ? [{ type: "SetParent", clips, parent, at }] : [{ type: "ClearParent", clips }];
}

/** Instant de la tête de lecture (secondes) aligné sur une image de la séquence, en flicks. */
export function frameAt(project: Project, seconds: number): number {
  const sequence = activeSequence(project);
  return sequence ? secondsToFlicks(snapToFrame(Math.max(0, seconds), sequence.fps)) : 0;
}

/**
 * Un objet nul à `at` (flicks), de la durée d'une image fixe par défaut : piste vidéo libre la
 * plus haute, sinon une nouvelle piste tout en haut (même transaction). Comme `addGraphicCommands`.
 */
export function addNullCommands(
  project: Project,
  at: number,
  id: string = newId(),
  durationFlicks?: number | null,
): { commands: Command_Deserialize[]; clip: string } | null {
  const sequence = activeSequence(project);
  if (!sequence) return null;
  const duration = durationFlicks ?? project.settings.still_image_duration;
  const commands: Command_Deserialize[] = [];
  let track = freeVideoTrack(sequence, at, at + duration);
  if (!track) {
    track = newId();
    commands.push({ type: "AddTrack", id: track, kind: "video", index: 0, name: null });
  }
  commands.push({ type: "AddNull", id, track, at, duration });
  return { commands, clip: id };
}

/** Ce qu'un plugin demande (`project.null.create`, Trackine) : un nul animé et ses enfants. */
export type NullRequest = {
  /** Début du nul dans la séquence (flicks). */
  at: number;
  /** Durée (flicks), par défaut celle d'une image fixe. */
  duration: number | null;
  /** Keyframes du nul, temps relatifs à son début (comme `PasteKeyframes`). */
  keys: CopiedKeyframe[];
  /** Clips à lier au nul : ils gardent leur image à `parentAt` puis le suivent. */
  children: string[];
  /** Instant de la séquence (flicks) où les enfants gardent leur image ; `null` = leur début. */
  parentAt: number | null;
};

/** Une seule transaction : piste si besoin, nul, ses keyframes, puis les liens. */
export function createNullCommands(
  project: Project,
  request: NullRequest,
  id: string = newId(),
): { commands: Command_Deserialize[]; clip: string } | null {
  const added = addNullCommands(project, request.at, id, request.duration);
  if (!added) return null;
  const commands = [...added.commands];
  if (request.keys.length > 0) {
    commands.push({ type: "PasteKeyframes", clip: id, at: 0, keys: request.keys });
  }
  commands.push(...parentCommands(request.children, id, request.parentAt));
  return { commands, clip: id };
}
