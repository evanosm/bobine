import type { Command_Deserialize, Project, Sequence } from "../../bindings";
import { mediaDuration } from "../../project/placement";
import { flicksToSeconds } from "../../time";

/**
 * Aperçu d'une proposition de l'IA sur la timeline (refonte, lot 3) : ce que la transaction
 * va faire, dessiné en hachures À SA PLACE avant qu'on l'applique. Calculé depuis les commandes
 * cochées de `proposal.ts`, sans rien appliquer.
 */
export type ProposalPreview = {
  /** Zones retirées (secondes, toutes pistes). */
  cuts: { start: number; end: number }[];
  /** Clips ajoutés ou modifiés (déjà présents dans la séquence) : surlignés. */
  changed: ReadonlySet<string>;
  /** Clips prévus (ajoutés ou déplacés) : où ils vont tomber, par piste. */
  planned: { trackId: string; start: number; end: number }[];
  /** Coupes prévues (scinder un clip) : un trait sur la piste du clip. */
  splits: { trackId: string; at: number }[];
};

/** Place prévue des clips posés, déplacés ou scindés par les commandes. */
export function plannedFromCommands(
  commands: Command_Deserialize[],
  sequence: Sequence | null,
  project: Project | null,
): Pick<ProposalPreview, "planned" | "splits"> {
  const planned: ProposalPreview["planned"] = [];
  const splits: ProposalPreview["splits"] = [];
  if (!sequence) return { planned, splits };
  const clipTrack = (id: string) => {
    for (const track of sequence.tracks) {
      const clip = track.clips.find((c) => c.id === id);
      if (clip) return { track, clip };
    }
    return null;
  };
  for (const command of commands) {
    if (command.type === "AddClip") {
      const asset = project?.media.find((m) => m.id === command.media);
      const full = project ? mediaDuration(project, asset) : 0;
      const duration = command.duration ?? Math.max(0, full - (command.source_in ?? 0));
      if (duration <= 0) continue;
      const start = flicksToSeconds(command.at);
      planned.push({ trackId: command.track, start, end: start + flicksToSeconds(duration) });
    } else if (command.type === "MoveClip") {
      const found = clipTrack(command.clip);
      if (!found) continue;
      const start = flicksToSeconds(command.at);
      planned.push({
        trackId: command.track ?? found.track.id,
        start,
        end: start + flicksToSeconds(found.clip.duration),
      });
    } else if (command.type === "SplitClip") {
      const found = clipTrack(command.clip);
      if (found) splits.push({ trackId: found.track.id, at: flicksToSeconds(command.at) });
    }
  }
  return { planned, splits };
}

/** Temps gagné par les zones retirées (secondes), chevauchements comptés une fois. */
export function removedSeconds(cuts: { start: number; end: number }[]): number {
  const sorted = [...cuts].sort((a, b) => a.start - b.start);
  let total = 0;
  let reach = Number.NEGATIVE_INFINITY;
  for (const cut of sorted) {
    const from = Math.max(cut.start, reach);
    if (cut.end > from) total += cut.end - from;
    reach = Math.max(reach, cut.end);
  }
  return total;
}
