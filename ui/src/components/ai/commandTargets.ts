import type { Command_Deserialize, ContextRef, Flicks, Project } from "../../bindings";
import { activeSequence } from "../../project/useProject";

/**
 * La cible d'une commande (V2) : ce que le curseur de l'agent désigne quand il rejoue la
 * proposition, et où va la tête de lecture quand on clique la commande dans la liste.
 * Fonction pure, testée dans `commandTargets.test.ts`.
 */
export type CommandTarget = {
  /** Éléments touchés, dans l'ordre. Vide : rien à montrer sur la timeline (média, format). */
  refs: ContextRef[];
  /** Instant de la timeline concerné (flicks), ou `null`. */
  time: Flicks | null;
};

export function commandTarget(
  command: Command_Deserialize,
  project: Project | null,
): CommandTarget {
  const sequence = activeSequence(project);
  const clips = sequence?.tracks.flatMap((t) => t.clips) ?? [];
  const startOf = (id: string) => clips.find((c) => c.id === id)?.timeline_start ?? null;
  const clip = (id: string): CommandTarget => ({
    refs: [{ kind: "clip", clip: id }],
    time: startOf(id),
  });
  const many = (ids: string[]): CommandTarget => ({
    refs: ids.map((id): ContextRef => ({ kind: "clip", clip: id })),
    time: ids.map(startOf).find((t) => t !== null) ?? null,
  });
  /** Une transition (V4) et l'instant de sa coupe (début du clip de droite). */
  const transitionTarget = (id: string): CommandTarget => {
    const found = sequence?.tracks.flatMap((t) => t.transitions ?? []).find((t) => t.id === id);
    return {
      refs: [{ kind: "transition", transition: id }],
      time: found ? startOf(found.to) : null,
    };
  };
  switch (command.type) {
    case "AddClip":
      return { refs: [{ kind: "track", track: command.track }], time: command.at };
    case "DuplicateClip":
    case "MoveClip":
      return { refs: [{ kind: "clip", clip: command.clip }], time: command.at };
    case "TrimClip":
    case "RollEdit":
    case "SlipClip":
    case "SlideClip":
    case "SetClipProp":
    case "ReplaceClipMedia":
    case "MoveEffect":
    case "DuplicateEffect":
    case "PunchIn":
      return clip(command.clip);
    case "SplitClip":
      return { refs: [{ kind: "clip", clip: command.clip }], time: command.at };
    case "SetKeyframe":
    case "RemoveKeyframe": {
      const start = startOf(command.clip);
      return {
        refs: [{ kind: "keyframe", clip: command.clip, prop: command.prop, time: command.time }],
        time: start === null ? null : start + command.time,
      };
    }
    case "DeleteClips":
    case "SetClipEnabled":
    case "AddEffect":
    case "RemoveEffect":
    case "SetEffect":
    case "ApplyEffectPreset":
    case "LinkClips":
    case "UnlinkClips":
      return many(command.clips);
    case "RippleDeleteRange":
    case "LiftRange":
      return {
        refs: [{ kind: "range", start: command.start, end: command.end }],
        time: command.start,
      };
    // Texte (V3) : la piste où le clip est posé, puis le clip lui-même.
    case "AddTextClip":
      return { refs: [{ kind: "track", track: command.track }], time: command.at };
    case "SetTextContent":
    case "SetTextAnimators":
    case "SetTextPath":
      return clip(command.clip);
    case "SetTextStyle":
      return many(command.clips);
    case "AddTrack":
      return { refs: [], time: null };
    case "RemoveTrack":
    case "SetTrackState":
      return { refs: [{ kind: "track", track: command.track }], time: null };
    case "AddMarker":
      return {
        refs: [{ kind: "marker", marker: command.marker.id }],
        time: command.marker.time,
      };
    case "UpdateMarker":
    case "RemoveMarker": {
      const marker = sequence?.markers.find((m) => m.id === command.id);
      return { refs: [{ kind: "marker", marker: command.id }], time: marker?.time ?? null };
    }
    case "SetMediaRange":
    case "RemoveMediaRange":
      return { refs: [{ kind: "media", media: command.media }], time: null };
    // V4 : fondus, vitesse, recadrage (les clips), transitions (la coupe).
    case "SetBlendMode":
    case "SetClipFade":
    case "SetClipSpeed":
    case "SetCrop":
    case "StaggerKeyframes":
      return many(command.clips);
    // V5 : keyframes désignés un par un.
    case "SetKeyframeEasing":
    case "MoveKeyframes":
    case "ScaleKeyframes":
    case "ReverseKeyframes": {
      const first = command.keys[0];
      const start = first ? startOf(first.clip) : null;
      return {
        refs: command.keys.map(
          (k): ContextRef => ({ kind: "keyframe", clip: k.clip, prop: k.prop, time: k.time }),
        ),
        time: first && start !== null ? start + first.time : null,
      };
    }
    case "PasteKeyframes": {
      const start = startOf(command.clip);
      return {
        refs: [{ kind: "clip", clip: command.clip }],
        time: start === null ? null : start + command.at,
      };
    }
    case "ClearAnimation":
      return clip(command.clip);
    case "AddTransition": {
      // Pas encore d'id de transition à l'écran : le clip à gauche de la coupe, et sa fin.
      const left = clips.find((c) => c.id === command.clip);
      return {
        refs: [{ kind: "clip", clip: command.clip }],
        time: left ? left.timeline_start + left.duration : null,
      };
    }
    case "SetTransitionParams":
      return transitionTarget(command.transition);
    case "RemoveTransition":
      return {
        refs: command.transitions.map(
          (transition): ContextRef => ({ kind: "transition", transition }),
        ),
        time:
          command.transitions.map((id) => transitionTarget(id).time).find((t) => t !== null) ??
          null,
      };
    default:
      // Format, compositions, import : rien à désigner sur la timeline.
      return { refs: [], time: null };
  }
}
