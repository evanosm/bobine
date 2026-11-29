import type { PrefDef } from "../prefs";

/** Réglages généraux (voir `../prefs.ts`). */
export const GENERAL_PREFS: readonly PrefDef[] = [
  {
    // Un seul interrupteur pour les habitués : ouvre d'office les sections Avancé (et Expert).
    key: "general.detail",
    section: "appearance",
    group: "interface",
    level: "essential",
    labelKey: "prefs.general.detail",
    type: "choice",
    default: "essential",
    choices: [
      { value: "essential", labelKey: "prefs.general.detailEssential" },
      { value: "advanced", labelKey: "prefs.general.detailAdvanced" },
      { value: "expert", labelKey: "prefs.general.detailExpert" },
    ],
  },
  {
    // Ambiance (2026-11-24) : aérée par défaut ; « Compacte » resserre par les mêmes tokens.
    key: "general.density",
    section: "appearance",
    group: "interface",
    level: "essential",
    labelKey: "prefs.general.density",
    type: "choice",
    default: "airy",
    choices: [
      { value: "airy", labelKey: "prefs.general.densityAiry" },
      { value: "compact", labelKey: "prefs.general.densityCompact" },
    ],
  },
  {
    // Copies de secours oubliées (arrêt brutal) : effacées après ce délai, 0 = jamais.
    key: "general.recoveryDays",
    section: "general",
    group: "backups",
    level: "expert",
    labelKey: "prefs.general.recoveryDays",
    type: "number",
    default: 14,
    min: 0,
    max: 90,
    step: 1,
    unitKey: "units.days",
  },
];
