import type { PrefDef } from "../prefs";

/** Réglages de lecture (voir `../prefs.ts`). */
export const PLAYBACK_PREFS: readonly PrefDef[] = [
  {
    // Qualité de lecture du viewer (0.3) : envoyée au moteur par `viewer/playbackQuality.ts`.
    key: "playback.quality",
    section: "playback",
    group: "playback",
    level: "essential",
    labelKey: "prefs.playback.quality",
    type: "choice",
    default: "auto",
    choices: [
      { value: "auto", labelKey: "prefs.playback.qualityAuto" },
      { value: "full", labelKey: "prefs.playback.qualityFull" },
      { value: "half", labelKey: "prefs.playback.qualityHalf" },
      { value: "quarter", labelKey: "prefs.playback.qualityQuarter" },
    ],
  },
];
