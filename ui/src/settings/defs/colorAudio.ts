import type { PrefDef } from "../prefs";

/** Réglages du domaine `colorAudio` (voir `../prefs.ts`). */
export const COLOR_AUDIO_PREFS: readonly PrefDef[] = [
  {
    // Niveau visé par « Ajuster au niveau cible » quand le préréglage d'export n'en donne pas.
    key: "colorAudio.targetLufs",
    section: "audio",
    group: "audio",
    level: "advanced",
    labelKey: "prefs.colorAudio.targetLufs",
    type: "number",
    default: -14,
    min: -30,
    max: -6,
    step: 1,
  },
  {
    // Dosage d'office de « Nettoyer la voix » (au-delà de 80 %, une voix sonne vite « aqueuse »).
    key: "colorAudio.cleanVoice",
    section: "audio",
    group: "audio",
    level: "advanced",
    labelKey: "prefs.colorAudio.cleanVoice",
    type: "number",
    default: 0.8,
    min: 0.1,
    max: 1,
    step: 0.05,
  },
];
