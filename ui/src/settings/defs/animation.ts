import type { PrefDef } from "../prefs";

/** Réglages du domaine `animation` : keyframes, entrées et sorties, mouvements (voir `../prefs.ts`). */
export const ANIMATION_PREFS: readonly PrefDef[] = [
  {
    // Courbe d'un keyframe NEUF (un keyframe remplacé garde la sienne). « Doux » = règle du moteur.
    key: "animation.defaultEasing",
    section: "editing",
    group: "animation",
    level: "advanced",
    labelKey: "prefs.animation.defaultEasing",
    type: "choice",
    default: "smooth",
    choices: [
      { value: "smooth", labelKey: "easings.names.smooth" },
      { value: "linear", labelKey: "easings.names.linear" },
      { value: "brake", labelKey: "easings.names.brake" },
      { value: "slowStart", labelKey: "easings.names.slowStart" },
      { value: "fastStop", labelKey: "easings.names.fastStop" },
    ],
  },
  {
    key: "animation.presetDuration",
    section: "editing",
    group: "animation",
    level: "advanced",
    labelKey: "prefs.animation.presetDuration",
    type: "number",
    default: 0.4,
    min: 0.1,
    max: 3,
    step: 0.05,
    unitKey: "units.seconds",
  },
  {
    // Cascade (0.6-A) : décalage entre deux clips, ramené à un nombre entier d'images.
    key: "animation.staggerStep",
    section: "editing",
    group: "animation",
    level: "advanced",
    labelKey: "prefs.animation.staggerStep",
    type: "number",
    default: 0.1,
    min: 0.02,
    max: 2,
    step: 0.02,
    unitKey: "units.seconds",
  },
  {
    // Rejouer le mouvement déplace la tête de lecture le temps du survol : certains le refusent.
    key: "animation.hoverPreview",
    section: "editing",
    group: "animation",
    level: "expert",
    labelKey: "prefs.animation.hoverPreview",
    type: "choice",
    default: "motion",
    choices: [
      { value: "motion", labelKey: "prefs.animation.hoverMotion" },
      { value: "still", labelKey: "prefs.animation.hoverStill" },
      { value: "off", labelKey: "prefs.animation.hoverOff" },
    ],
  },
];
