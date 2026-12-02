import type { AgentQuestion } from "../../bindings";
import { tk } from "../../i18n";

/**
 * Questions à choix de Bob (`ask_user`, 2026-12-01) : la demande s'est arrêtée sur une vraie
 * ambiguïté. Une réponse renvoie la demande d'origine complétée, en texte simple, comme
 * « Reprendre ma demande » : « <demande> — réponse : <choix> ».
 */

/** Réponse retenue par question ; `null` : pas encore choisie, la réponse par défaut vaut. */
export type Answers = readonly (string | null)[];

/** La demande d'origine complétée des réponses (celle par défaut pour une question laissée). */
export function answerPrompt(
  prompt: string,
  questions: readonly AgentQuestion[],
  answers: Answers,
): string {
  const chosen = questions.map((q, i) => answers[i] ?? q.default);
  if (questions.length === 1) {
    return tk("agentSidebar.questionAnswer", { prompt, answer: chosen[0] });
  }
  const pairs = questions
    .map((q, i) => tk("agentSidebar.questionPair", { question: q.question, answer: chosen[i] }))
    .join(" ; ");
  return tk("agentSidebar.questionAnswers", { prompt, answers: pairs });
}

/**
 * Un clic sur une réponse (ou une réponse écrite dans « Autre ») : une seule question, la demande
 * part (`send`) ; plusieurs, la réponse est retenue et « Envoyer mes réponses » les envoie.
 */
export function choose(
  prompt: string,
  questions: readonly AgentQuestion[],
  answers: Answers,
  index: number,
  answer: string,
): { answers: Answers; send: string | null } {
  const text = answer.trim();
  if (!text) return { answers, send: null };
  const next = questions.map((_, i) => (i === index ? text : (answers[i] ?? null)));
  return {
    answers: next,
    send: questions.length === 1 ? answerPrompt(prompt, questions, next) : null,
  };
}
