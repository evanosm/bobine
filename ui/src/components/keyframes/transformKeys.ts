import {
  type Clip,
  type ClipValues,
  type Command_Deserialize,
  commands,
  type PropPath,
  type Sequence,
} from "../../bindings";
import { keysOf } from "../../project/animation";
import { run } from "../../project/dispatch";
import { newKeyEasing } from "../../project/easings";
import { playheadStore } from "../../project/playhead";
import { activeSequence, projectStore } from "../../project/useProject";
import { selectionStore } from "../../state/selection";
import { secondsToFlicks, snapToFrame } from "../../time";

/**
 * « Poser un keyframe sur toute la transformation » (audit 04, n° 4 ; Option+K de Final Cut) :
 * position, échelle, rotation et opacité des clips choisis, à la tête de lecture, avec leur
 * valeur du moment (calculée par Rust). Une transaction.
 */

const TRANSFORM: PropPath[] = ["position", "scale", "rotation", "opacity"];

/** Clips qu'on peut animer ainsi : visuels, sous la tête de lecture. */
export function transformTargets(sequence: Sequence, ids: string[], at: number): Clip[] {
  return sequence.tracks
    .filter((t) => t.kind === "video")
    .flatMap((t) => t.clips)
    .filter(
      (c) => ids.includes(c.id) && at >= c.timeline_start && at <= c.timeline_start + c.duration,
    );
}

/** Commandes pour un clip, d'après ses valeurs à l'instant `local` (relatif au clip). */
export function transformKeyCommands(
  clip: Clip,
  values: ClipValues,
  local: number,
  halfFrame: number,
): Command_Deserialize[] {
  // L'échelle X/Y n'entre que si elle est déjà animée (sinon un keyframe inutile par clip).
  const props =
    keysOf(clip, "scale_xy").length > 0 ? [...TRANSFORM, "scale_xy" as const] : TRANSFORM;
  return props.map((prop) => {
    const replaced = keysOf(clip, prop).some((k) => Math.abs(k.time - local) <= halfFrame);
    const value =
      prop === "position"
        ? { x: values.position.x ?? 0, y: values.position.y ?? 0 }
        : prop === "scale_xy"
          ? { x: values.scale_xy.x ?? 1, y: values.scale_xy.y ?? 1 }
          : prop === "scale"
            ? (values.scale ?? 1)
            : prop === "rotation"
              ? (values.rotation ?? 0)
              : (values.opacity ?? 1);
    return {
      type: "SetKeyframe",
      clip: clip.id,
      prop,
      time: local,
      value,
      easing: replaced ? null : newKeyEasing(prop),
    };
  });
}

export function canAddTransformKeys(): boolean {
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return false;
  const at = secondsToFlicks(playheadStore.get().seconds);
  return transformTargets(sequence, selectionStore.get().clips, at).length > 0;
}

export async function addTransformKeys(): Promise<void> {
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return;
  const at = secondsToFlicks(snapToFrame(playheadStore.get().seconds, sequence.fps));
  const halfFrame = secondsToFlicks(sequence.fps.den / sequence.fps.num / 2);
  const clips = transformTargets(sequence, selectionStore.get().clips, at);
  const list = (
    await Promise.all(
      clips.map(async (clip) => {
        const values = await commands.getClipValues(clip.id, at);
        if (!values) return [];
        const local = Math.min(Math.max(0, at - clip.timeline_start), clip.duration);
        return transformKeyCommands(clip, values, local, halfFrame);
      }),
    )
  ).flat();
  if (list.length > 0) await run("history.addTransformKeys", list);
}
