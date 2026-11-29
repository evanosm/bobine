import {
  type Clip,
  type Command_Deserialize,
  type CommandError,
  type CropPatch,
  commands,
  type FadeCurve,
  type Keyframe,
  type RetimeMode,
  type Sequence,
  type SpeedPreset,
  type SpeedSound,
  type Track,
  type TransitionKind,
} from "../bindings";
import i18n, { tk } from "../i18n";
import { reportIpcError } from "../lib/ipc";
import { notify } from "../lib/notifications";
import { createStore, newId } from "../lib/store";
import { selectionStore } from "../state/selection";
import { FLICKS_PER_SECOND, flicksToSeconds, secondsToFlicks, snapToFrame } from "../time";
import { mediaOf } from "./clipSource";
import { fadeSeconds } from "./clipTiming";
import { run, translateCommandError } from "./dispatch";
import { playheadStore } from "./playhead";
import { activeSequence, projectStore } from "./useProject";

/**
 * Fondus, transitions, vitesse, recadrage et incrustation (V4), déclenchés par la timeline,
 * l'Inspector, la barre contextuelle, le panneau Transitions, le clavier et la palette. Ces
 * fonctions ne font que PRÉPARER des commandes : `dispatch` les valide et les applique.
 */

/** Durée par défaut d'un fondu posé au clavier (knowledge/12) et d'une transition. */
export const DEFAULT_FADE_SECONDS = 0.5;
export const DEFAULT_TRANSITION_SECONDS = 0.5;
/** Transition posée par le raccourci (fondu enchaîné). */
export const DEFAULT_TRANSITION: TransitionKind = "crossfade";

/** Les 8 transitions livrées (le flou, V6, réutilise le flou gaussien des effets). */
export const TRANSITION_KINDS: TransitionKind[] = [
  "crossfade",
  "dip_to_black",
  "dip_to_white",
  "push",
  "slide",
  "zoom",
  "wipe",
  "blur",
];

function sequence(): Sequence | null {
  return activeSequence(projectStore.get().project);
}

function trackOf(seq: Sequence, clipId: string): Track | undefined {
  return seq.tracks.find((t) => t.clips.some((c) => c.id === clipId));
}

function clipById(seq: Sequence, clipId: string): Clip | undefined {
  return seq.tracks.flatMap((t) => t.clips).find((c) => c.id === clipId);
}

// ---------------------------------------------------------------------------------------
// Fondus
// ---------------------------------------------------------------------------------------

/**
 * Fondu sur un bord des clips : `seconds` = 0 le retire. La durée est bornée pour que les
 * deux fondus tiennent dans le clip. `curve` absent : courbe actuelle, sinon par défaut.
 */
export function setFade(
  clipIds: string[],
  edge: "in" | "out",
  seconds: number,
  curve?: FadeCurve,
): Promise<boolean> {
  const seq = sequence();
  if (!seq || clipIds.length === 0) return Promise.resolve(false);
  const list: Command_Deserialize[] = [];
  for (const id of clipIds) {
    const clip = clipById(seq, id);
    if (!clip) continue;
    const { fadeIn, fadeOut } = fadeSeconds(clip);
    const other = edge === "in" ? fadeOut : fadeIn;
    const room = Math.max(0, flicksToSeconds(clip.duration) - other);
    const duration = secondsToFlicks(snapToFrame(Math.min(Math.max(0, seconds), room), seq.fps));
    const change = { duration, curve: curve ?? null };
    list.push({
      type: "SetClipFade",
      clips: [id],
      fade_in: edge === "in" ? change : null,
      fade_out: edge === "out" ? change : null,
    });
  }
  return run(edge === "in" ? "history.fadeIn" : "history.fadeOut", list);
}

/** Raccourci : fondu de durée par défaut (0,5 s) sur la sélection. */
export function fadeSelection(edge: "in" | "out"): void {
  void setFade(selectionStore.get().clips, edge, DEFAULT_FADE_SECONDS);
}

// ---------------------------------------------------------------------------------------
// Transitions
// ---------------------------------------------------------------------------------------

export type Cut = { track: Track; left: Clip; right: Clip; at: number };

/** Toutes les coupes (deux clips collés) des pistes vidéo et audio non verrouillées. */
export function cutsOf(seq: Sequence): Cut[] {
  const cuts: Cut[] = [];
  for (const track of seq.tracks) {
    if (track.locked) continue;
    for (let i = 0; i + 1 < track.clips.length; i++) {
      const left = track.clips[i];
      const right = track.clips[i + 1];
      if (!left || !right) continue;
      if (left.timeline_start + left.duration !== right.timeline_start) continue;
      cuts.push({ track, left, right, at: flicksToSeconds(right.timeline_start) });
    }
  }
  return cuts;
}

/**
 * La coupe la plus proche de `seconds` : sur les pistes vidéo d'abord (la transition y pose
 * aussi le fondu enchaîné du son lié), sinon sur l'audio. `null` s'il n'y en a pas.
 */
export function nearestCut(seq: Sequence, seconds: number): Cut | null {
  const cuts = cutsOf(seq);
  const pick = (list: Cut[]) =>
    list.reduce<Cut | null>(
      (best, cut) =>
        !best || Math.abs(cut.at - seconds) < Math.abs(best.at - seconds) ? cut : best,
      null,
    );
  return pick(cuts.filter((c) => c.track.kind === "video")) ?? pick(cuts);
}

/**
 * Coupe visée par une transition posée au clic ou au clavier (audit P1-2) : celle d'un clip
 * sélectionné (sa fin, sinon son début), sinon la plus proche de la tête de lecture.
 */
export function targetCut(seq: Sequence, selected: readonly string[], seconds: number): Cut | null {
  const cuts = cutsOf(seq);
  for (const id of selected) {
    const cut = cuts.find((c) => c.left.id === id) ?? cuts.find((c) => c.right.id === id);
    if (cut) return cut;
  }
  return nearestCut(seq, seconds);
}

/** Coupe qu'une vignette du panneau Transitions vise au survol : la timeline l'allume. */
export const transitionHoverStore = createStore<{ trackId: string; at: number } | null>(null);

function isCommandError(value: unknown): value is CommandError {
  return typeof value === "object" && value !== null && "code" in value;
}

/**
 * Pose une transition sur la coupe à la fin de `left`. Sans assez de matière, le message le
 * dit et propose de la raccourcir à la durée possible (knowledge/12, V4).
 */
export async function addTransition(
  left: string,
  kind: TransitionKind,
  seconds = DEFAULT_TRANSITION_SECONDS,
): Promise<boolean> {
  const seq = sequence();
  if (!seq) return false;
  const duration = secondsToFlicks(snapToFrame(seconds, seq.fps));
  const command: Command_Deserialize = {
    type: "AddTransition",
    id: newId(),
    clip: left,
    kind,
    duration,
    direction: null,
    easing: null,
    with_audio: null,
  };
  try {
    await commands.dispatch({
      label: tk("history.addTransition", { kind: tk(`transitions.kinds.${kind}`) }),
      origin: "user",
      commands: [command],
    });
    return true;
  } catch (error) {
    if (isCommandError(error) && error.code === "not_enough_material") {
      const available = flicksToSeconds(error.available);
      if (available * FLICKS_PER_SECOND >= 1 && available > 0) {
        const shorter = Math.round(available * 100) / 100;
        notify("error", i18n.t("transitions.noMaterial", { seconds: shorter }), {
          label: i18n.t("transitions.shorten", { seconds: shorter }),
          run: () => void addTransition(left, kind, available),
        });
      } else {
        notify("error", i18n.t("transitions.noMaterialAtAll"));
      }
      return false;
    }
    notify("error", translateCommandError(error));
    return false;
  }
}

/** Raccourci : la transition par défaut sur la coupe du clip sélectionné, sinon la plus proche de la tête. */
export function addDefaultTransition(): void {
  const seq = sequence();
  if (!seq) return;
  const cut = targetCut(seq, selectionStore.get().clips, playheadStore.get().seconds);
  if (!cut) {
    notify("info", i18n.t("transitions.noCut"));
    return;
  }
  void addTransition(cut.left.id, DEFAULT_TRANSITION);
}

export function removeTransition(id: string): void {
  void run("history.removeTransition", [{ type: "RemoveTransition", transitions: [id] }]);
}

// ---------------------------------------------------------------------------------------
// Vitesse
// ---------------------------------------------------------------------------------------

export function setSpeed(clipIds: string[], rate: number, ripple: boolean): void {
  if (clipIds.length === 0) return;
  void run("history.speed", [{ type: "SetClipSpeed", clips: clipIds, rate, ripple }], {
    percent: Math.round(rate * 100),
  });
}

/**
 * Courbe de vitesse à durée gardée (0.6.5, par défaut) : le clip garde sa longueur, c'est la
 * matière lue qui change. Sinon, la durée suit la courbe (et `ripple` décale la suite).
 */
export const keepDurationStore = createStore(true);

/** Aperçu dans le viewer de commandes de vitesse (rien dans l'historique), `[]` pour l'arrêter. */
function showSpeed(list: Command_Deserialize[]): void {
  void commands
    .showInViewer(list.length > 0 ? { label: "", origin: "user", commands: list } : null)
    .catch(reportIpcError);
}

function speedCurveCommand(
  clipIds: string[],
  curve: { preset: SpeedPreset } | { keyframes: Keyframe<number>[] },
  ripple: boolean,
): Command_Deserialize {
  return {
    type: "SetSpeedCurve",
    clips: clipIds,
    preset: "preset" in curve ? curve.preset : null,
    keyframes: "keyframes" in curve ? curve.keyframes : null,
    sound: null,
    ripple,
    keep_duration: keepDurationStore.get(),
  };
}

/** Aperçu dans le viewer d'une courbe de vitesse (rien dans l'historique), `null` pour l'arrêter. */
export function previewSpeedCurve(
  clipIds: string[],
  curve: { preset: SpeedPreset } | { keyframes: Keyframe<number>[] } | null,
  ripple: boolean,
): void {
  showSpeed(curve ? [speedCurveCommand(clipIds, curve, ripple)] : []);
}

/** Courbe de vitesse (E1) posée d'un préréglage. */
export function setSpeedPreset(clipIds: string[], preset: SpeedPreset, ripple: boolean): void {
  if (clipIds.length === 0) return;
  void run("history.speedCurve", [speedCurveCommand(clipIds, { preset }, ripple)]);
}

/** Courbe de vitesse modifiée dans l'éditeur (points, poignées) : une transaction. */
export function setSpeedKeyframes(
  clipIds: string[],
  keyframes: Keyframe<number>[],
  ripple: boolean,
): Promise<boolean> {
  if (clipIds.length === 0) return Promise.resolve(false);
  return run("history.speedCurve", [speedCurveCommand(clipIds, { keyframes }, ripple)]);
}

/**
 * Cale une image (0.6.5) : celle montrée à `frameAt` (temps de séquence) s'affichera à `to`, la
 * courbe se refait autour, la durée du clip reste. Une image déjà calée à `frameAt` se déplace.
 */
export function pinSpeedFrame(clip: string, frameAt: number, to: number): Promise<boolean> {
  return run("history.speedPin", [{ type: "PinSpeedFrame", clip, frame_at: frameAt, to }]);
}

/** Aperçu dans le viewer d'une image calée ailleurs, `null` pour l'arrêter. */
export function previewSpeedPin(clip: string, pin: { frameAt: number; to: number } | null): void {
  showSpeed(pin ? [{ type: "PinSpeedFrame", clip, frame_at: pin.frameAt, to: pin.to }] : []);
}

/** Libère une image calée (son point reste sur la courbe). */
export function unpinSpeedFrame(clip: string, at: number): void {
  void run("history.speedUnpin", [{ type: "UnpinSpeedFrame", clip, at }]);
}

/** Son pendant la vitesse : suivi ou coupé. */
export function setSpeedSound(clipIds: string[], sound: SpeedSound): void {
  if (clipIds.length === 0) return;
  void run("history.speedSound", [{ type: "SetSpeedSound", clips: clipIds, sound }]);
}

/** Traitement du ralenti (0.6.5) : images répétées ou mélangées. */
export function setRetime(clipIds: string[], mode: RetimeMode): void {
  if (clipIds.length === 0) return;
  void run("history.retime", [{ type: "SetRetime", clips: clipIds, mode }]);
}

/** Lecture inverse (ou à l'endroit) des clips. */
export function reverseClips(clipIds: string[], reversed: boolean): void {
  if (clipIds.length === 0) return;
  void run(reversed ? "history.reverse" : "history.forward", [
    { type: "ReverseClip", clips: clipIds, reversed },
  ]);
}

/**
 * Arrêt sur image : l'image de la tête de lecture si elle est sur le clip, sinon celle du
 * milieu, figée 3 s (durée par défaut du moteur) ; la suite recule.
 */
export function freezeFrame(clip: Clip, playhead: number): void {
  const inside = playhead >= clip.timeline_start && playhead < clip.timeline_start + clip.duration;
  const at = inside ? playhead : clip.timeline_start + Math.floor(clip.duration / 2);
  void run("history.freeze", [
    { type: "FreezeFrame", clip: clip.id, at, new_id: newId(), duration: null },
  ]);
}

// ---------------------------------------------------------------------------------------
// Recadrage et incrustation (position et échelle d'un clip dans un coin)
// ---------------------------------------------------------------------------------------

export function setCrop(clipIds: string[], crop: CropPatch): void {
  if (clipIds.length === 0) return;
  void run("history.crop", [{ type: "SetCrop", clips: clipIds, crop }]);
}

export type PipCorner = "top_left" | "top_right" | "bottom_left" | "bottom_right" | "full";

/** Échelle d'une incrustation posée en un clic. */
export const PIP_SCALE = 0.35;

/**
 * Position et échelle d'une incrustation dans un coin (marge de 4 % du petit côté), ou plein
 * cadre. `size` : taille affichée du clip à l'échelle 1 (pixels de séquence).
 */
export function pipPlacement(
  corner: PipCorner,
  canvas: { width: number; height: number },
  size: { width: number; height: number },
): { scale: number; x: number; y: number } {
  if (corner === "full") return { scale: 1, x: 0, y: 0 };
  const margin = 0.04 * Math.min(canvas.width, canvas.height);
  const halfW = (size.width * PIP_SCALE) / 2;
  const halfH = (size.height * PIP_SCALE) / 2;
  const x = canvas.width / 2 - margin - halfW;
  const y = canvas.height / 2 - margin - halfH;
  return {
    scale: PIP_SCALE,
    x: corner.endsWith("left") ? -x : x,
    y: corner.startsWith("top") ? -y : y,
  };
}

/** Pose les clips (vidéo) en incrustation dans un coin, en une transaction. */
export function placePip(clipIds: string[], corner: PipCorner): void {
  const seq = sequence();
  const project = projectStore.get().project;
  if (!seq || !project) return;
  const list: Command_Deserialize[] = [];
  for (const id of clipIds) {
    const clip = clipById(seq, id);
    const track = trackOf(seq, id);
    if (!clip || track?.kind !== "video") continue;
    const media = mediaOf(clip);
    const info = media ? project.media.find((m) => m.id === media)?.info : null;
    // Taille du clip « ajusté au cadre » (un média) ; un dessin est déjà en pixels.
    const fit = info
      ? Math.min(seq.width / Math.max(1, info.width), seq.height / Math.max(1, info.height))
      : 1;
    const size = info
      ? { width: info.width * fit, height: info.height * fit }
      : { width: seq.width, height: seq.height };
    const place = pipPlacement(corner, seq, size);
    list.push(
      { type: "SetClipProp", clip: id, prop: "scale", value: place.scale },
      { type: "SetClipProp", clip: id, prop: "position", value: { x: place.x, y: place.y } },
    );
  }
  void run("history.pip", list);
}
