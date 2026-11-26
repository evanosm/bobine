import type { Bindings } from "./shortcuts";

/**
 * Préréglages de raccourcis (R-5, audit du 2026-11-24). « Bobine » = `default-shortcuts.json`
 * tel quel (aucune surcharge). Les deux autres sont des tables de DIFFÉRENCES avec Bobine, pour
 * les seules actions qui existent chez nous : une touche de Premiere sans action de Bobine
 * (étirer la durée, R chez Premiere et chez Final Cut) n'y figure pas.
 *
 * NON VÉRIFIÉ contre les pages officielles : la page d'Adobe répond 403 et celle d'Apple n'a
 * pas été relue ligne à ligne. Tables écrites de mémoire des réglages d'usine ; à confirmer
 * dans les deux logiciels avant d'annoncer une équivalence complète.
 *
 * Une touche avec Option + lettre s'écrit par POSITION (`alt+code:keyf`) : sous macOS, Option+F
 * donne « ƒ » et ne serait jamais reconnue par caractère (voir `shortcuts.ts`).
 */
export type PresetId = "bobine" | "premiere" | "finalcut";

export const PRESET_IDS: readonly PresetId[] = ["bobine", "premiere", "finalcut"];

export const PRESETS: Record<PresetId, Bindings> = {
  bobine: {},
  premiere: {
    // Rasoir = C, édition en roulement = N, aimantation = S (sur Bobine : B, R, N).
    "timeline.toolBlade": ["c"],
    "timeline.toolRoll": ["n"],
    "timeline.snapping": ["s"],
    // Ajouter une coupe = ⌘K chez Premiere : la palette de Bobine cède sa touche.
    "timeline.cut": ["mod+k"],
    "view.palette": ["mod+shift+p"],
    "timeline.defaultTransition": ["mod+d"],
    // Adapter la séquence à la fenêtre = barre oblique inverse.
    "timeline.zoomFit": ["\\"],
    // Avant / après de Bobine cède donc sa touche (menu Affichage, ou à réaffecter).
  },
  finalcut: {
    // Outil Sélection = A, Découper (trim) = T, Décaler le contenu (slip) = S.
    "timeline.toolSelect": ["a"],
    "timeline.toolRoll": ["t"],
    "timeline.toolSlip": ["s"],
    // Insérer = W, Ajouter à la fin = E ; Q et W du rognage passent sur ⌥[ et ⌥].
    "media.place": ["w"],
    "media.append": ["e"],
    // Étendre la coupe jusqu'à la tête de lecture = Maj+X chez Final Cut (E y ajoute à la fin).
    "timeline.extendEdit": ["shift+x"],
    "timeline.rippleTrimStart": ["alt+code:bracketleft"],
    "timeline.rippleTrimEnd": ["alt+code:bracketright"],
    // Partager / exporter = ⌘E, arrêt sur image = ⌥F.
    "file.export": ["mod+e"],
  },
};
