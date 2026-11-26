import type { PrefDef } from "../prefs";
import { AGENT_PREFS } from "./agent";
import { ANIMATION_PREFS } from "./animation";
import { COLOR_AUDIO_PREFS } from "./colorAudio";
import { EDITING_PREFS } from "./editing";
import { EXPORT_PREFS } from "./export";
import { GENERAL_PREFS } from "./general";
import { MEDIA_PREFS } from "./media";
import { PLAYBACK_PREFS } from "./playback";

/** Un fichier par domaine : chaque lot n'édite que le sien. */
export const ALL_PREF_DEFS: readonly PrefDef[] = [
  ...GENERAL_PREFS,
  ...EDITING_PREFS,
  ...PLAYBACK_PREFS,
  ...MEDIA_PREFS,
  ...ANIMATION_PREFS,
  ...COLOR_AUDIO_PREFS,
  ...EXPORT_PREFS,
  ...AGENT_PREFS,
];
