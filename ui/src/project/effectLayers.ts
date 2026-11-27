import type { Clip, ClipEffect, Command_Deserialize, Project, Sequence, Track } from "../bindings";
import { newId } from "../lib/store";
import { secondsToFlicks, snapToFrame } from "../time";
import type { EffectTile } from "./effects";
import { rangeIsFree } from "./placement";
import { activeSequence } from "./useProject";

/**
 * Calques d'effets et effets de piste (0.6-F), côté UI. Un calque d'effets est un clip sans
 * image dont la pile travaille tout ce qui est sous sa piste ; un effet de piste s'applique à
 * chaque clip de sa piste (valeurs fixes, pistes vidéo seulement). Tout passe par les commandes
 * de Rust (`AddAdjustmentLayer`, `AddTrackEffect` & co), annulables.
 */

export function isEffectLayer(clip: Clip): boolean {
  return clip.source.type === "adjustment";
}

/** Les effets d'une piste (champ omis du JSON quand la pile est vide). */
export function trackEffectsOf(track: Track): ClipEffect[] {
  return track.effects ?? [];
}

/**
 * Pose un calque d'effets. Sur une sélection : il couvre les clips choisis et se pose au-dessus
 * du plus haut d'entre eux. Sinon : à la tête de lecture, de la durée d'une image fixe, au-dessus
 * de tout ce qui est à l'image. Piste libre la plus proche au-dessus, sinon une nouvelle piste
 * juste au-dessus (même transaction).
 */
export function addEffectLayerCommands(
  project: Project,
  selected: string[],
  playheadSeconds: number,
  id: string = newId(),
): { commands: Command_Deserialize[]; clip: string } | null {
  const sequence = activeSequence(project);
  if (!sequence) return null;
  const tracks = sequence.tracks;
  const picked = tracks.flatMap((track, index) =>
    track.kind === "video"
      ? track.clips.filter((c) => selected.includes(c.id)).map((clip) => ({ clip, index }))
      : [],
  );
  let start: number;
  let end: number;
  if (picked.length > 0) {
    start = Math.min(...picked.map((p) => p.clip.timeline_start));
    end = Math.max(...picked.map((p) => p.clip.timeline_start + p.clip.duration));
  } else {
    start = secondsToFlicks(snapToFrame(Math.max(0, playheadSeconds), sequence.fps));
    end = start + project.settings.still_image_duration;
  }
  // La piste à dépasser : celle du clip choisi le plus haut, ou de tout ce qui est à l'image.
  const covered =
    picked.length > 0 ? picked.map((p) => p.index) : contentTracks(sequence, start, end);
  const below = covered.length > 0 ? Math.min(...covered) : tracks.length;
  const commands: Command_Deserialize[] = [];
  let track = closestFreeAbove(sequence, below, start, end);
  if (!track) {
    track = newId();
    commands.push({
      type: "AddTrack",
      id: track,
      kind: "video",
      index: covered.length > 0 ? below : 0,
      name: null,
    });
  }
  commands.push({
    type: "AddAdjustmentLayer",
    id,
    track,
    at: start,
    duration: end - start,
    mode: null,
  });
  return { commands, clip: id };
}

/** Index des pistes vidéo qui ont un clip sur [start, end). */
function contentTracks(sequence: Sequence, start: number, end: number): number[] {
  return sequence.tracks.flatMap((track, index) =>
    track.kind === "video" && !rangeIsFree(track, start, end) ? [index] : [],
  );
}

/** La piste vidéo libre sur [start, end) la plus proche AU-DESSUS de l'index `below`. */
function closestFreeAbove(
  sequence: Sequence,
  below: number,
  start: number,
  end: number,
): string | null {
  for (let index = Math.min(below, sequence.tracks.length) - 1; index >= 0; index--) {
    const track = sequence.tracks[index];
    if (track?.kind === "video" && !track.locked && !track.muted && rangeIsFree(track, start, end))
      return track.id;
  }
  return null;
}

/**
 * Commandes d'une vignette du panneau Effets posée sur une piste. Le zoom d'impact écrit des
 * keyframes : une piste n'en a pas (rien). Piste audio ou verrouillée : rien.
 */
export function trackTileCommands(
  tile: EffectTile,
  track: Track,
  effectId: string = newId(),
): Command_Deserialize[] {
  if (tile.kind === "punch_in" || track.kind !== "video" || track.locked) return [];
  return [
    {
      type: "AddTrackEffect",
      track: track.id,
      effect: effectId,
      kind: tile.kind,
      preset: tile.preset,
      index: null,
    },
  ];
}
