import type { Clip, Command_Deserialize, Project, Sequence, Track } from "../bindings";
import { newId } from "../lib/store";
import { behaviorMotionAt } from "./behaviors";
import { ease } from "./easings";
import { numberAt, type Point, vecAt } from "./motion";
import { IDENTITY, type ParentFrame, parentFrameAt, thenFrame, turn } from "./parenting";
import { sequenceEnd } from "./placement";
import { activeSequence } from "./useProject";

/**
 * Caméra 2D (0.6-C), comme `crates/core/src/camera.rs` : une caméra est un clip `camera` sur une
 * piste vidéo ; son cadre s'anime par les keyframes ordinaires du clip (`position` = point
 * regardé, `scale` = zoom, `rotation` = roulis). Elle cadre les pistes vidéo SOUS la sienne ; la
 * plus haute piste affichée qui en joue une gagne. Parallaxe : `f = 1 / (1 + depth)`, déplacement
 * × f, zoom ^ f, roulis entier. Le repère s'applique APRÈS celui des parents. Même formule des
 * deux côtés (valeurs de référence communes dans `camera.test.ts` et `camera.rs`), sinon les
 * poignées du viewer mentent sur l'image.
 */

export const MIN_DEPTH = -0.75;
export const MAX_DEPTH = 50;
export const MIN_ZOOM = 0.01;
export const MAX_ZOOM = 100;

export type CameraView = { position: Point; zoom: number; rotation: number };
export type ActiveCamera = { track: number; clip: Clip; view: CameraView };
export type CameraLinkValue = { screenFixed: boolean; depth: number };

export const isCamera = (clip: Clip): boolean => clip.source.type === "camera";

const clampZoom = (z: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, z));

/** Le réglage d'un calque (champ omis du JSON à son défaut). */
export function cameraLinkOf(clip: Clip): CameraLinkValue {
  return {
    screenFixed: clip.props.camera?.screen_fixed ?? false,
    depth: clip.props.camera?.depth ?? 0,
  };
}

/** Part du mouvement de la caméra que voit un calque à cette profondeur. */
export function parallax(depth: number): number {
  return 1 / (1 + depth);
}

/** Inverse d'une similitude, identité si elle écrase tout (comme `ParentFrame::inverse`). */
function inverse(frame: ParentFrame): ParentFrame {
  if (!Number.isFinite(frame.scale) || Math.abs(frame.scale) < 1e-6) return IDENTITY;
  const back = { offset: { x: 0, y: 0 }, scale: 1 / frame.scale, rotation: -frame.rotation };
  const o = turn(back, frame.offset);
  return { ...back, offset: { x: -o.x, y: -o.y } };
}

/**
 * Cadre d'un clip caméra à `now` (flicks de la séquence) : son transform et ses comportements
 * (caméra à main du lot B : `behaviorMotionAt`, comme `view_of`), puis ses parents.
 */
export function cameraViewOf(sequence: Sequence, camera: Clip, now: number): CameraView {
  const local = now - camera.timeline_start;
  const t = camera.props.transform;
  const shake = behaviorMotionAt(camera, local);
  const zoom = clampZoom(numberAt(t.scale, local) * shake.scale);
  const position = vecAt(t.position, local);
  const own: ParentFrame = {
    offset: { x: position.x + shake.dx, y: position.y + shake.dy },
    scale: 1 / zoom,
    rotation: numberAt(t.rotation, local) + shake.rotation,
  };
  const world = thenFrame(own, parentFrameAt(sequence, camera, now));
  return {
    position: world.offset,
    zoom: clampZoom(1 / world.scale),
    rotation: world.rotation,
  };
}

/**
 * Cadre entre deux caméras à la part `t` (déjà passée par l'easing) : point regardé et roulis en
 * ligne droite, zoom sur une échelle logarithmique. Comme `blend_views` (Rust).
 */
export function blendViews(a: CameraView, b: CameraView, t: number): CameraView {
  const lerp = (x: number, y: number) => x + (y - x) * t;
  return {
    position: { x: lerp(a.position.x, b.position.x), y: lerp(a.position.y, b.position.y) },
    zoom: clampZoom(Math.exp(lerp(Math.log(a.zoom), Math.log(b.zoom)))),
    rotation: lerp(a.rotation, b.rotation),
  };
}

const playsAt = (c: Clip, now: number) =>
  c.enabled && c.timeline_start <= now && now < c.timeline_start + c.duration;

/** Caméra jouée par une piste à `now`, transition entre deux caméras comprise (`camera_on`). */
function cameraOn(
  sequence: Sequence,
  track: Track,
  index: number,
  now: number,
): ActiveCamera | null {
  for (const tr of track.transitions ?? []) {
    const from = track.clips.find((c) => c.id === tr.from);
    const to = track.clips.find((c) => c.id === tr.to);
    if (!from || !to || !from.enabled || !to.enabled) continue;
    const lead = Math.trunc(tr.duration / 2);
    const start = to.timeline_start - lead;
    if (now < start || now >= start + tr.duration) continue;
    if (!isCamera(from) || !isCamera(to)) break;
    const t = ease(tr.easing, (now - start) / Math.max(1, tr.duration));
    const clip = now < to.timeline_start ? from : to;
    const view = blendViews(cameraViewOf(sequence, from, now), cameraViewOf(sequence, to, now), t);
    return { track: index, clip, view };
  }
  const clip = track.clips.find((c) => isCamera(c) && playsAt(c, now));
  return clip ? { track: index, clip, view: cameraViewOf(sequence, clip, now) } : null;
}

/** La caméra active à `now` : la plus haute des pistes vidéo affichées qui en joue une. */
export function activeCamera(sequence: Sequence, now: number): ActiveCamera | null {
  for (const [index, track] of sequence.tracks.entries()) {
    if (track.kind !== "video" || track.muted) continue;
    const found = cameraOn(sequence, track, index, now);
    if (found) return found;
  }
  return null;
}

/** Ce que la caméra fait à un calque qui la suit (à appliquer après ses parents). */
export function layerFrame(view: CameraView, link: CameraLinkValue): ParentFrame {
  if (link.screenFixed) return IDENTITY;
  const f = parallax(link.depth);
  return inverse({
    offset: { x: view.position.x * f, y: view.position.y * f },
    scale: view.zoom ** -f,
    rotation: view.rotation,
  });
}

/** Repère de caméra d'un clip de la piste d'index `track` (identité hors caméra). */
export function cameraFrame(camera: ActiveCamera | null, track: number, clip: Clip): ParentFrame {
  if (!camera || track <= camera.track || clip.source.type === "adjustment") return IDENTITY;
  return layerFrame(camera.view, cameraLinkOf(clip));
}

/** La séquence a-t-elle au moins une caméra (les réglages par calque n'ont de sens qu'alors) ? */
export function hasCamera(sequence: Sequence): boolean {
  return sequence.tracks.some((t) => t.kind === "video" && t.clips.some(isCamera));
}

/**
 * Pose une caméra à `at` (flicks), jusqu'à la fin du montage (une image fixe au moins), sur une
 * piste AU-DESSUS de tout : la piste du haut si c'est une piste vidéo vide, sinon une nouvelle
 * piste en tête (même transaction). Tout ce qui est dessous la suit ; un titre à garder fixe se
 * règle « Fixé à l'écran ».
 */
export function addCameraCommands(
  project: Project,
  at: number,
  id: string = newId(),
): { commands: Command_Deserialize[]; clip: string } | null {
  const sequence = activeSequence(project);
  if (!sequence) return null;
  const end = Math.max(sequenceEnd(sequence), at + project.settings.still_image_duration);
  const top = sequence.tracks[0];
  const commands: Command_Deserialize[] = [];
  let track: string;
  if (top && top.kind === "video" && top.clips.length === 0 && !top.locked && !top.muted) {
    track = top.id;
  } else {
    track = newId();
    commands.push({ type: "AddTrack", id: track, kind: "video", index: 0, name: null });
  }
  commands.push({ type: "AddCamera", id, track, at, duration: end - at });
  return { commands, clip: id };
}

/** Régler « fixé à l'écran » ou la profondeur de calques (un champ à la fois). */
export function cameraLinkCommands(
  clips: string[],
  change: { screenFixed?: boolean; depth?: number },
): Command_Deserialize[] {
  if (clips.length === 0) return [];
  return [
    {
      type: "SetCameraLink",
      clips,
      screen_fixed: change.screenFixed ?? null,
      depth:
        change.depth === undefined
          ? null
          : Math.min(MAX_DEPTH, Math.max(MIN_DEPTH, Number(change.depth.toFixed(2)))),
    },
  ];
}

/** Un calque peut-il se régler pour la caméra (piste vidéo, ni caméra ni calque d'effets) ? */
export function followsCameraSetting(clip: Clip, trackKind: string): boolean {
  return trackKind === "video" && !["camera", "adjustment", "null"].includes(clip.source.type);
}
