import type {
  Command_Deserialize,
  Project,
  Sequence,
  TextStylePatch_Deserialize,
  Vec2,
} from "../bindings";
import { newId } from "../lib/store";
import { secondsToFlicks, snapToFrame } from "../time";
import { rangeIsFree } from "./placement";
import { activeSequence } from "./useProject";

/**
 * Poser un texte (V3) à la tête de lecture. Fonctions PURES : elles
 * préparent une transaction, `run` l'applique. Le clip va sur la piste vidéo la plus haute
 * libre à cet endroit ; s'il n'y en a pas, une nouvelle piste vidéo est créée au-dessus
 * (dans la même transaction : une seule étape d'annulation). Testé dans `graphics.test.ts`.
 */
export type GraphicContent = {
  kind: "text";
  text: string;
  style?: TextStylePatch_Deserialize;
  position?: Vec2;
};

export function addGraphicCommands(
  project: Project,
  seconds: number,
  content: GraphicContent,
  // Piste visée par un dépôt : prise si elle est libre, sinon la piste libre habituelle.
  preferredTrack?: string,
): { commands: Command_Deserialize[]; clip: string } | null {
  const sequence = activeSequence(project);
  if (!sequence) return null;
  const at = secondsToFlicks(snapToFrame(Math.max(0, seconds), sequence.fps));
  const duration = project.settings.still_image_duration;
  const commands: Command_Deserialize[] = [];
  const wanted = sequence.tracks.find((t) => t.id === preferredTrack);
  let track =
    wanted && wanted.kind === "video" && !wanted.locked && rangeIsFree(wanted, at, at + duration)
      ? wanted.id
      : freeVideoTrack(sequence, at, at + duration);
  if (!track) {
    track = newId();
    // Tout en haut : un titre passe au-dessus des images.
    commands.push({ type: "AddTrack", id: track, kind: "video", index: 0, name: null });
  }
  const id = newId();
  commands.push({
    type: "AddTextClip",
    id,
    track,
    at,
    duration,
    text: content.text,
    style: content.style ?? null,
    position: content.position ?? null,
    mode: null,
  });
  return { commands, clip: id };
}

/** Piste vidéo non verrouillée la plus haute (affichée en premier) libre sur [start, end). */
export function freeVideoTrack(sequence: Sequence, start: number, end: number): string | null {
  const track = sequence.tracks.find(
    (t) => t.kind === "video" && !t.locked && !t.muted && rangeIsFree(t, start, end),
  );
  return track?.id ?? null;
}
