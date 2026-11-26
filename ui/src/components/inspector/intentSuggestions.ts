import type { AppliedRow } from "./appliedRows";

/**
 * Suggestions de la ligne « Que veux-tu changer ? » (prototype Propriétés) : 3 ou 4 demandes
 * à Bob tirées du clip choisi et de ce qui y est déjà appliqué. Module pur (testé) : des ids,
 * dont le libellé est AUSSI la demande envoyée (`inspector.intent.suggestions.<id>`).
 */
export type IntentSubject = "video" | "image" | "audio" | "text" | "shape" | "other";

export type IntentSuggestion =
  | "cleanVoice"
  | "slowZoom"
  | "removeZoom"
  | "louder"
  | "fadeInOut"
  | "entrance"
  | "readable"
  | "lowerThird";

export type IntentContext = {
  subject: IntentSubject;
  /** La vidéo a du son (ou son clip audio lié est choisi). */
  hasAudio: boolean;
  /** Le nettoyage de la voix est déjà réglé sur le clip son. */
  voiceCleaned: boolean;
  /** Plusieurs clips sans lien entre eux. */
  multiple: boolean;
  rows: AppliedRow[];
};

const MAX = 4;

export function intentSuggestions(context: IntentContext): IntentSuggestion[] {
  const { subject, hasAudio, multiple, rows, voiceCleaned } = context;
  const has = (test: (row: AppliedRow) => boolean) => rows.some((r) => !r.pending && test(r));
  const zoomed = has((r) => r.kind === "motion" && (r.prop === "scale" || r.prop === "scale_xy"));
  const faded = has((r) => r.kind === "fade" || r.kind === "entry" || r.kind === "exit");
  const zoom: IntentSuggestion = zoomed ? "removeZoom" : "slowZoom";

  let list: IntentSuggestion[];
  if (multiple) {
    list = faded ? [] : ["fadeInOut"];
  } else {
    switch (subject) {
      case "video":
        list = [...(hasAudio && !voiceCleaned ? ["cleanVoice" as const] : []), zoom];
        break;
      case "image":
        list = [zoom, ...(faded ? [] : ["fadeInOut" as const])];
        break;
      case "audio":
        list = [
          ...(voiceCleaned ? [] : ["cleanVoice" as const]),
          "louder",
          ...(faded ? [] : ["fadeInOut" as const]),
        ];
        break;
      case "text":
        list = [...(faded ? [] : ["entrance" as const]), "readable", "lowerThird"];
        break;
      case "shape":
        list = faded ? [] : ["entrance"];
        break;
      default:
        list = [];
    }
  }
  return list.slice(0, MAX);
}
