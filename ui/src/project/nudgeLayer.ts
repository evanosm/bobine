import type { Command_Deserialize, Sequence } from "../bindings";
import { selectionStore } from "../state/selection";
import { secondsToFlicks, snapToFrame } from "../time";
import { run } from "./dispatch";
import { vecAt } from "./motion";
import { editableIds } from "./placement";
import { playheadStore } from "./playhead";
import { activeSequence, projectStore } from "./useProject";

/**
 * Commandes qui décalent la position des calques sélectionnés de (dx, dy) pixels de séquence,
 * à `seconds` : une valeur fixe, ou une keyframe à l'instant courant si la position est animée
 * (comme un déplacement à la souris). Pistes son et verrouillées ignorées. PURE, testée.
 */
export function nudgeLayerCommands(
  sequence: Sequence,
  selected: readonly string[],
  seconds: number,
  dx: number,
  dy: number,
): Command_Deserialize[] {
  const ok = new Set(editableIds(sequence, selected));
  const at = secondsToFlicks(snapToFrame(seconds, sequence.fps));
  return sequence.tracks
    .filter((track) => track.kind === "video")
    .flatMap((track) => track.clips)
    .filter((clip) => ok.has(clip.id))
    .map((clip): Command_Deserialize => {
      const local = Math.min(Math.max(0, at - clip.timeline_start), clip.duration);
      const position = vecAt(clip.props.transform.position, local);
      const value = { x: Math.round(position.x + dx), y: Math.round(position.y + dy) };
      return clip.props.transform.position.type === "keyframed"
        ? { type: "SetKeyframe", clip: clip.id, prop: "position", time: local, value, easing: null }
        : { type: "SetClipProp", clip: clip.id, prop: "position", value };
    });
}

/** Décale les calques sélectionnés au clavier (alternative aux poignées du viewer). */
export function nudgeLayers(dx: number, dy: number): void {
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence) return;
  const commands = nudgeLayerCommands(
    sequence,
    selectionStore.get().clips,
    playheadStore.get().seconds,
    dx,
    dy,
  );
  if (commands.length > 0) void run("history.transform", commands);
}
