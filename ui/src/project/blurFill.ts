import type { Clip, Command_Deserialize, Project, Sequence } from "../bindings";
import { newId } from "../lib/store";
import { selectionStore } from "../state/selection";
import { mediaOf } from "./clipSource";
import { run } from "./dispatch";
import { activeSequence, projectStore } from "./useProject";

/**
 * Fond flou (P2) : pour remplir le cadre derrière un clip qui ne l'occupe pas (une vidéo
 * verticale dans une séquence horizontale, ou l'inverse). En UNE transaction : une copie du
 * média sur une piste neuve SOUS le clip (même plage, sans son), agrandie jusqu'à couvrir le
 * cadre, avec un flou gaussien fort. Le clip lui-même ne bouge pas.
 */

/** Marge d'agrandissement : le flou mange les bords, la copie déborde un peu du cadre. */
const BLEED = 1.04;

/** Part du cadre que le média couvre une fois « ajusté » : 1 = déjà plein cadre. */
export function coverFactor(
  sequence: { width: number; height: number },
  media: { width: number; height: number },
): number {
  const fit = Math.min(sequence.width / media.width, sequence.height / media.height);
  const cover = Math.max(sequence.width / media.width, sequence.height / media.height);
  return cover / fit;
}

function plainSpeed(clip: Clip): boolean {
  const speed = clip.props.speed;
  return !speed || (speed.type === "constant" && (speed.rate ?? 1) === 1);
}

/**
 * Commandes du fond flou pour `clipIds` (clips vidéo d'un média, à vitesse normale, qui ne
 * remplissent pas déjà le cadre). Vide si rien ne convient.
 */
export function blurFillCommands(project: Project, clipIds: string[]): Command_Deserialize[] {
  const sequence: Sequence | null = activeSequence(project);
  if (!sequence) return [];
  const commands: Command_Deserialize[] = [];
  for (const id of clipIds) {
    const trackIndex = sequence.tracks.findIndex((t) => t.clips.some((c) => c.id === id));
    const track = sequence.tracks[trackIndex];
    const clip = track?.clips.find((c) => c.id === id);
    if (!track || !clip || track.kind !== "video" || !plainSpeed(clip)) continue;
    const media = project.media.find((m) => m.id === mediaOf(clip));
    const info = media?.info;
    if (!media || !info || info.width === 0 || info.height === 0) continue;
    const factor = coverFactor(sequence, info);
    if (factor < 1.01) continue;
    const back = newId();
    const backTrack = newId();
    const effect = newId();
    // `AddClip` crée le son lié (`<id>.a<n>`) sur des pistes audio LIBRES et échoue s'il n'y en
    // a pas : des pistes audio temporaires le reçoivent, puis le son (qui doublerait celui du
    // clip) et ces pistes sont retirés. Délié d'abord : supprimer un clip supprime ses liés.
    const streams = Array.from({ length: info.audio_streams }, (_, n) => n + 1);
    const spare = streams.map(() => newId());
    commands.push(
      // Piste neuve juste dessous (un index plus grand est plus bas dans l'empilement).
      { type: "AddTrack", id: backTrack, kind: "video", index: trackIndex + 1, name: null },
      ...spare.map(
        (s): Command_Deserialize => ({
          type: "AddTrack",
          id: s,
          kind: "audio",
          index: null,
          name: null,
        }),
      ),
      {
        type: "AddClip",
        id: back,
        media: media.id,
        track: backTrack,
        at: clip.timeline_start,
        source_in: clip.source_in,
        duration: clip.duration,
        mode: null,
      },
    );
    if (streams.length > 0) {
      commands.push(
        { type: "UnlinkClips", clips: [back] },
        { type: "DeleteClips", clips: streams.map((n) => `${back}.a${n}`), ripple: false },
        ...spare.map((s): Command_Deserialize => ({ type: "RemoveTrack", track: s })),
      );
    }
    commands.push(
      { type: "SetClipProp", clip: back, prop: "scale", value: factor * BLEED },
      {
        type: "AddEffect",
        clips: [back],
        effect,
        kind: "gaussian_blur",
        preset: "strong",
        index: null,
      },
    );
  }
  return commands;
}

/** Geste : fond flou derrière les clips choisis (ou ceux donnés). */
export function blurFill(clipIds: string[] = selectionStore.get().clips): void {
  const project = projectStore.get().project;
  if (!project) return;
  const list = blurFillCommands(project, clipIds);
  if (list.length > 0) void run("history.blurFill", list);
}
