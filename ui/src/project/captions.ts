import type {
  CaptionPlan,
  CaptionWord,
  Clip,
  Command_Deserialize,
  Sequence,
  Track,
} from "../bindings";
import { FLICKS_PER_SECOND, frameToFlicks } from "../time";
import { applyStyleCommand, type CaptionStyleId } from "./captionStyles";
import { textOf } from "./clipSource";

/**
 * Sous-titres (0.6.3) : une piste vidéo de rôle `captions`, un clip texte par sous-titre qui garde
 * ses mots (`TextSource.caption`, temps relatifs au début du clip). Le Rust fait foi (coupes,
 * scinder, fusionner : `crates/core/src/captions.rs`) ; ici seulement la lecture et les commandes.
 */

/** Une ligne de sous-titre : le clip, son texte et le temps de ses mots. */
export type CaptionLine = {
  clip: Clip;
  track: Track;
  text: string;
  words: CaptionWord[];
  /** Début sur la timeline, en secondes. */
  start: number;
  end: number;
};

export function isCaptionsTrack(track: Pick<Track, "role">): boolean {
  return track.role === "captions";
}

export function captionTracks(sequence: Sequence | null | undefined): Track[] {
  return (sequence?.tracks ?? []).filter(isCaptionsTrack);
}

/** Les sous-titres de la séquence (toutes pistes de sous-titres), dans l'ordre du temps. */
export function captionLines(sequence: Sequence | null | undefined): CaptionLine[] {
  const lines: CaptionLine[] = [];
  for (const track of captionTracks(sequence)) {
    for (const clip of track.clips) {
      const text = textOf(clip);
      if (!text) continue;
      lines.push({
        clip,
        track,
        text: text.text,
        words: text.caption?.words ?? [],
        start: clip.timeline_start / FLICKS_PER_SECOND,
        end: (clip.timeline_start + clip.duration) / FLICKS_PER_SECOND,
      });
    }
  }
  return lines.sort((a, b) => a.start - b.start);
}

/** Les mots d'un texte, comme `captions::tokens` côté Rust (séparés par une espace ou un retour). */
export function wordsOf(text: string): string[] {
  return text.split(/\s+/).filter((word) => word.length > 0);
}

/**
 * Nombre de mots FINIS avant le curseur d'un champ : le « avant le mot n° » de `SplitCaption`
 * (curseur au début d'un mot : on scinde avant lui ; au milieu : avant ce mot ; à sa fin : après).
 */
export function wordsBefore(text: string, caret: number): number {
  let count = 0;
  for (const match of text.matchAll(/\S+/g)) {
    if (match.index + match[0].length <= caret) count++;
  }
  return count;
}

/** Le mot actif (karaoké, lecture) à `local` flicks depuis le début du clip, ou -1. */
export function activeWord(words: CaptionWord[], local: number): number {
  return words.findIndex((word) => local >= word.start && local < word.end);
}

/** « Scinder avant le mot k » : 0 < k < nombre de mots. */
export function canSplitAt(line: CaptionLine, before: number): boolean {
  return before > 0 && before < line.words.length;
}

export function splitCommand(
  line: CaptionLine,
  before: number,
  newId: string,
): Command_Deserialize {
  return { type: "SplitCaption", clip: line.clip.id, before_word: before, new_id: newId };
}

/** La ligne qui suit celle-ci sur la même piste, si elle existe. */
export function nextLine(lines: CaptionLine[], line: CaptionLine): CaptionLine | null {
  const same = lines.filter((l) => l.track.id === line.track.id);
  const index = same.findIndex((l) => l.clip.id === line.clip.id);
  return same[index + 1] ?? null;
}

export function mergeCommand(first: CaptionLine, second: CaptionLine): Command_Deserialize {
  return { type: "MergeCaptions", first: first.clip.id, second: second.clip.id };
}

/** Décale toute la piste de `frames` images (négatif : plus tôt). */
export function shiftCommand(
  track: Track,
  frames: number,
  sequence: Sequence,
): Command_Deserialize {
  return { type: "ShiftCaptions", track: track.id, delta: frameToFlicks(frames, sequence.fps) };
}

export function setTextCommand(line: CaptionLine, text: string): Command_Deserialize {
  return { type: "SetTextContent", clip: line.clip.id, text };
}

/**
 * Les commandes de « Générer » : les pistes de sous-titres existantes sont retirées (régénérer
 * remplace, une seule étape d'annulation) puis `AddCaptions` pose la nouvelle, au style choisi
 * (`SetCaptionStyle` dans la même transaction).
 */
export function generateCommands(
  plan: Pick<CaptionPlan, "command">,
  sequence: Sequence,
  style: CaptionStyleId = "pill",
): Command_Deserialize[] {
  if (!plan.command) return [];
  const removed = captionTracks(sequence).map(
    (track): Command_Deserialize => ({ type: "RemoveTrack", track: track.id }),
  );
  return [
    ...removed,
    { type: "AddCaptions", ...plan.command },
    applyStyleCommand({ id: plan.command.track }, style, sequence),
  ];
}
