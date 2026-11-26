import { type Clip, commands, type Sequence, type Track } from "../bindings";
import { reportIpcError } from "../lib/ipc";
import { createStore } from "../lib/store";
import { pref } from "../settings/prefs";
import { run } from "./dispatch";
import { activeSequence, projectStore } from "./useProject";

/**
 * « Nettoyer la voix » : la réduction de bruit pour la voix (RNNoise), réglée par UNE intensité
 * du clip son (`clean_voice`, de 0 = coupé à 1). Un seul réglage, une seule étape d'annulation.
 */

/** Intensité du nettoyage d'un clip, ou `null` s'il n'est pas nettoyé. */
export function voiceIntensity(clip: Clip): number | null {
  const amount = clip.props.clean_voice ?? 0;
  return amount > 0 ? amount : null;
}

export function defaultVoiceIntensity(): number {
  return pref<number>("colorAudio.cleanVoice");
}

/** Règle le nettoyage des clips son : une seule transaction, un seul Annuler. */
export function cleanVoice(clips: Clip[], intensity: number): Promise<boolean> {
  if (clips.length === 0) return Promise.resolve(false);
  return run("mixer.history.cleanVoice", [
    { type: "SetCleanVoice", clips: clips.map((c) => c.id), amount: intensity },
  ]);
}

/** Coupe le nettoyage de la voix. */
export function removeCleanVoice(clips: Clip[]): Promise<boolean> {
  if (clips.length === 0) return Promise.resolve(false);
  return run("mixer.history.removeCleanVoice", [
    { type: "SetCleanVoice", clips: clips.map((c) => c.id), amount: 0 },
  ]);
}

/** Les clips audio d'une piste (le mixage nettoie la piste entière). */
export function clipsOfTrack(track: Track): Clip[] {
  return [...track.clips];
}

export function audioTracks(sequence: Sequence | null): Track[] {
  return sequence?.tracks.filter((t) => t.kind === "audio") ?? [];
}

export function currentAudioTracks(): Track[] {
  return audioTracks(activeSequence(projectStore.get().project));
}

/**
 * Avant / après (US-7.2) : `true` tant que le bouton « maintenir pour écouter sans » est tenu.
 * La lecture joue alors le son brut des clips nettoyés ; rien n'entre dans l'historique, le
 * projet ne change pas et l'export reste nettoyé (contournement dans le mixeur de la lecture).
 */
export const rawVoiceStore = createStore(false);

/** Tient ou relâche l'écoute sans nettoyage ; un seul message par changement. */
export function holdRawVoice(held: boolean): void {
  if (rawVoiceStore.get() === held) return;
  rawVoiceStore.set(held);
  void commands.setCleanVoiceBypass(held).catch(reportIpcError);
}
