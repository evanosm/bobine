/**
 * Suggestion de Bob dans l'Inspector (ambiance du 2026-11-24) : UNE carte, seulement quand un
 * signal LOCAL déjà là la justifie. Aujourd'hui, un seul signal : le transcript du média (déjà
 * calculé, relu tel quel) montre des blancs dans la plage du clip. Aucun appel réseau, aucune
 * analyse nouvelle : la vraie découpe reste celle de la suppression des silences (Rust, VAD),
 * lancée par « Voir » et montrée en proposition.
 */

/** Une plage parlée du transcript, en secondes du MÉDIA. */
export type Speech = { start: number; end: number };

/** Un clip candidat : sa plage dans le média et la parole connue de ce média (`null` = pas de transcript). */
export type SuggestionCandidate = {
  clip: string;
  sourceIn: number;
  sourceOut: number;
  speech: Speech[] | null;
};

export type BobSuggestion = { kind: "silences"; clip: string; count: number };

/** Plus court blanc compté : le silence minimal par défaut (0,5 s) plus la marge gardée de chaque côté (0,15 s). */
export const MIN_GAP_SECONDS = 0.8;

/**
 * Blancs entre deux paroles dans [from, to] (secondes du média) d'au moins `minGap`. Seuls les
 * blancs ENTRE deux paroles comptent : le début et la fin du clip ne sont pas des blancs à couper.
 */
export function countGaps(speech: Speech[], from: number, to: number, minGap: number): number {
  const spans = speech
    .filter((s) => Number.isFinite(s.start) && Number.isFinite(s.end) && s.end > s.start)
    .sort((a, b) => a.start - b.start);
  let count = 0;
  let previousEnd: number | null = null;
  for (const span of spans) {
    if (previousEnd !== null && span.start > previousEnd) {
      const overlap = Math.min(span.start, to) - Math.max(previousEnd, from);
      if (overlap >= minGap) count += 1;
    }
    previousEnd = previousEnd === null ? span.end : Math.max(previousEnd, span.end);
  }
  return count;
}

/**
 * La suggestion à montrer, ou `null`. Rien pendant une proposition en cours ou un calcul de
 * silences, rien pour un clip dont on a dit « Plus tard », et le premier clip qui a des blancs.
 */
export function chooseBobSuggestion(input: {
  candidates: SuggestionCandidate[];
  dismissed: ReadonlySet<string>;
  busy: boolean;
  minGap?: number;
}): BobSuggestion | null {
  if (input.busy) return null;
  const minGap = input.minGap ?? MIN_GAP_SECONDS;
  for (const candidate of input.candidates) {
    if (!candidate.speech || input.dismissed.has(candidate.clip)) continue;
    const count = countGaps(candidate.speech, candidate.sourceIn, candidate.sourceOut, minGap);
    if (count > 0) return { kind: "silences", clip: candidate.clip, count };
  }
  return null;
}

/** Parole d'un transcript : les mots datés, sinon la phrase entière. */
export function speechOf(
  segments: {
    start: number | null;
    end: number | null;
    words: { start: number | null; end: number | null }[];
  }[],
): Speech[] {
  return segments.flatMap((segment) => {
    const words = segment.words.flatMap((w) =>
      w.start !== null && w.end !== null ? [{ start: w.start, end: w.end }] : [],
    );
    if (words.length > 0) return words;
    return segment.start !== null && segment.end !== null
      ? [{ start: segment.start, end: segment.end }]
      : [];
  });
}
