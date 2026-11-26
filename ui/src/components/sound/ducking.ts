import type {
  Command_Deserialize,
  DuckingChange_Deserialize as DuckingChange,
  Track,
  TrackDucking,
} from "../../bindings";
import i18n from "../../i18n";
import { notify } from "../../lib/notifications";
import { run } from "../../project/dispatch";
import { activeSequence, projectStore } from "../../project/useProject";
import { secondsToFlicks } from "../../time";

/**
 * Ducking (2026-11-25) : un réglage de PISTE. Le mixeur baisse la piste en direct pendant que
 * les pistes de rôle Voix ont du son, à la lecture comme à l'export : déplacer ou couper des
 * clips est suivi sans rien refaire, aucune keyframe n'est écrite.
 */

/** Le réglage par défaut, le même que `TrackDucking::default` côté Rust. */
export const DEFAULT_DUCKING: TrackDucking = {
  enabled: false,
  amount_db: -12,
  attack: secondsToFlicks(0.05),
  release: secondsToFlicks(0.5),
};

/** Le réglage de la piste (absent du projet tant qu'il n'a jamais changé). */
export function duckingOf(track: Track): TrackDucking {
  return track.ducking ?? DEFAULT_DUCKING;
}

/** Une piste baisse sous la voix : réglage activé, et ce n'est pas elle-même une voix. */
export function isDucked(track: Track): boolean {
  return duckingOf(track).enabled && track.role !== "voice";
}

export function trackStateCommand(
  track: string,
  patch: { role?: Track["role"] | undefined; ducking?: DuckingChange | undefined },
): Command_Deserialize {
  return {
    type: "SetTrackState",
    track,
    muted: null,
    solo: null,
    locked: null,
    name: null,
    volume_db: null,
    pan: null,
    role: patch.role ?? null,
    ducking: patch.ducking ?? null,
  };
}

/** Change le ducking d'une piste : une étape d'annulation. */
export function setTrackDucking(track: Track, change: DuckingChange): void {
  void run("mixer.history.duckingSetting", [trackStateCommand(track.id, { ducking: change })]);
}

/** Pistes de voix : celles marquées « Voix », sinon celles dont un clip est lié à une image. */
function guessVoices(tracks: Track[]): Track[] {
  const marked = tracks.filter((t) => t.role === "voice");
  if (marked.length > 0) return marked;
  return tracks.filter((t) => t.clips.some((c) => c.link != null));
}

/**
 * « Baisser la musique sous la voix » en une transaction : les pistes de voix devinées prennent
 * le rôle Voix, les autres pistes son avec des clips baissent sous elles. `null` s'il manque
 * une voix ou une autre piste.
 */
export function duckUnderVoiceCommands(tracks: Track[]): Command_Deserialize[] | null {
  const audio = tracks.filter((t) => t.kind === "audio" && t.clips.length > 0);
  const voices = guessVoices(audio);
  const others = audio.filter((t) => !voices.includes(t));
  if (voices.length === 0 || others.length === 0) return null;
  return [
    ...voices
      .filter((t) => t.role !== "voice")
      .map((t) => trackStateCommand(t.id, { role: "voice" })),
    ...others
      .filter((t) => !duckingOf(t).enabled)
      .map((t) => trackStateCommand(t.id, { ducking: { enabled: true } })),
  ];
}

/** Action « Baisser la musique sous la voix » (menu Son, palette, Inspector). */
export function duckUnderVoice(): void {
  const sequence = activeSequence(projectStore.get().project);
  const list = duckUnderVoiceCommands(sequence?.tracks ?? []);
  if (list === null) {
    notify("info", i18n.t("ducking.needBoth"));
    return;
  }
  if (list.length === 0) {
    notify("info", i18n.t("ducking.already"));
    return;
  }
  void run("mixer.history.ducking", list).then((done) => {
    if (done) notify("ok", i18n.t("ducking.done"));
  });
}
