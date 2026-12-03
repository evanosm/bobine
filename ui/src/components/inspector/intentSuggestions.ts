import type { AppliedRow } from "./appliedRows";

/**
 * Suggestions de la ligne « Que veux-tu changer ? » (prototype Propriétés) : des demandes à Bob
 * tirées du clip choisi et de ce qui y est déjà appliqué. Module pur (testé) : des ids, dont le
 * libellé est AUSSI la demande envoyée (`inspector.intent.suggestions.<id>`).
 *
 * Depuis le 2026-12-03, Bob ne fait plus que dérusher et habiller une sélection
 * (`docs/ia/derush-et-effets-v1.md`) : seules des demandes d'habillage sont proposées.
 */
export type IntentSubject = "video" | "image" | "audio" | "text" | "shape" | "other";

export type IntentSuggestion = "slowZoom" | "impactZoom" | "hookTitle" | "nameTag";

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
  const { subject, multiple, rows } = context;
  const zoomed = rows.some(
    (r) => !r.pending && r.kind === "motion" && (r.prop === "scale" || r.prop === "scale_xy"),
  );
  const zoom: IntentSuggestion[] = zoomed ? [] : ["slowZoom"];
  let list: IntentSuggestion[];
  if (multiple) {
    list = ["hookTitle"];
  } else {
    switch (subject) {
      case "video":
        list = [...zoom, "impactZoom", "hookTitle", "nameTag"];
        break;
      case "image":
        list = [...zoom, "hookTitle"];
        break;
      default:
        list = [];
    }
  }
  return list.slice(0, MAX);
}
