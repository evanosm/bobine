import type { PrefDef } from "../prefs";

/** Réglages du domaine `editing` (voir `../prefs.ts`). */
export const EDITING_PREFS: readonly PrefDef[] = [
  {
    // Suppr referme le trou (CapCut, FCP) ; décoché : Suppr laisse un vide (Lift de Premiere).
    // Maj+Suppr fait toujours l'inverse.
    key: "editing.deleteCloses",
    section: "editing",
    group: "timeline",
    level: "advanced",
    labelKey: "prefs.editing.deleteCloses",
    type: "boolean",
    default: true,
  },
  {
    // Dépôt d'un média sur une place prise : nouvelle piste (rien ne bouge) ou insertion (la
    // suite recule). Ctrl/Cmd pendant le dépôt fait l'autre ; Alt remplace ce qui est dessous.
    key: "editing.dropMode",
    section: "editing",
    group: "timeline",
    level: "expert",
    labelKey: "prefs.editing.dropMode",
    type: "choice",
    default: "newTrack",
    choices: [
      { value: "newTrack", labelKey: "prefs.editing.dropNewTrack" },
      { value: "insert", labelKey: "prefs.editing.dropInsert" },
    ],
  },
  {
    // Paliers de la navette JKL (appuis répétés sur L ou J).
    key: "editing.shuttleSpeeds",
    section: "playback",
    group: "playback",
    level: "expert",
    labelKey: "prefs.editing.shuttleSpeeds",
    type: "choice",
    default: "2,4,8",
    choices: [
      { value: "2,4,8", labelKey: "prefs.editing.shuttle248" },
      { value: "1.5,2,4,8", labelKey: "prefs.editing.shuttleFine" },
      { value: "2,4,8,16", labelKey: "prefs.editing.shuttleFast" },
    ],
  },
];
