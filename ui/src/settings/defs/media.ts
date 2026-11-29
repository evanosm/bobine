import type { PrefDef } from "../prefs";

/** Réglages du domaine `media` (voir `../prefs.ts`). */
export const MEDIA_PREFS: readonly PrefDef[] = [
  {
    key: "media.openOn",
    section: "playback",
    group: "media",
    level: "advanced",
    type: "choice",
    default: "click",
    labelKey: "prefs.media.openOn",
    choices: [
      { value: "click", labelKey: "prefs.media.openOnClick" },
      { value: "doubleClick", labelKey: "prefs.media.openOnDoubleClick" },
    ],
  },
  {
    key: "media.sortDefault",
    section: "playback",
    group: "media",
    level: "advanced",
    type: "choice",
    default: "added",
    labelKey: "prefs.media.sortDefault",
    choices: [
      { value: "added", labelKey: "media.sort.added" },
      { value: "name", labelKey: "media.sort.name" },
      { value: "date", labelKey: "media.sort.date" },
      { value: "duration", labelKey: "media.sort.duration" },
      { value: "resolution", labelKey: "media.sort.resolution" },
      { value: "kind", labelKey: "media.sort.kind" },
    ],
  },
  {
    key: "media.hoverPreview",
    section: "playback",
    group: "media",
    level: "advanced",
    type: "boolean",
    default: true,
    labelKey: "prefs.media.hoverPreview",
  },
];
