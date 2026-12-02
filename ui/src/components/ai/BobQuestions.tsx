import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { AgentQuestion } from "../../bindings";
import { Button } from "../ui/Button";
import { type Answers, answerPrompt, choose } from "./questions";

/**
 * Questions à choix sous la réponse de Bob : chaque réponse est un bouton (celle par défaut en
 * avant), « Autre » ouvre un champ. Une seule question : un clic renvoie la demande ; deux : les
 * réponses se choisissent puis partent ensemble. Désactivé une fois la conversation repartie.
 * Sert aussi dans la fenêtre détachée (l'envoi passe par l'action `send`).
 */
export function BobQuestions({
  questions,
  prompt,
  disabled,
  onSend,
}: {
  questions: readonly AgentQuestion[];
  /** La demande d'origine, complétée de la réponse à l'envoi. */
  prompt: string;
  disabled: boolean;
  onSend: (text: string) => void;
}) {
  const { t } = useTranslation();
  const [answers, setAnswers] = useState<Answers>(() => questions.map(() => null));
  const [other, setOther] = useState<number | null>(null);
  const [otherText, setOtherText] = useState("");
  const multi = questions.length > 1;

  const pick = (index: number, answer: string) => {
    const next = choose(prompt, questions, answers, index, answer);
    setAnswers(next.answers);
    setOther(null);
    setOtherText("");
    if (next.send) onSend(next.send);
  };

  return (
    <div className="flex flex-col gap-3">
      {questions.map((q, qi) => {
        const current = answers[qi] ?? q.default;
        const typed = answers[qi] !== null && !q.choices.includes(current);
        return (
          <fieldset key={q.question} className="flex min-w-0 flex-col gap-1.5">
            <legend className="mb-1.5 text-sm text-fg">{q.question}</legend>
            <div className="flex flex-wrap gap-1.5">
              {q.choices.map((choice) => (
                <Button
                  key={choice}
                  variant={choice === current ? "primary" : "secondary"}
                  aria-pressed={multi ? choice === current : undefined}
                  disabled={disabled}
                  onClick={() => pick(qi, choice)}
                >
                  {choice}
                </Button>
              ))}
              <Button
                variant={typed ? "primary" : "ghost"}
                aria-expanded={other === qi}
                disabled={disabled}
                onClick={() => {
                  setOther(other === qi ? null : qi);
                  setOtherText("");
                }}
              >
                {typed ? current : t("agentSidebar.questionOther")}
              </Button>
            </div>
            {other === qi && !disabled && (
              <input
                // biome-ignore lint/a11y/noAutofocus: le champ s'ouvre sur un clic explicite sur « Autre »
                autoFocus
                className="h-field min-w-0 field px-3 text-sm text-fg outline-none placeholder:text-fg-subtle"
                aria-label={t("agentSidebar.questionOtherLabel", { question: q.question })}
                placeholder={t("agentSidebar.questionOtherLabel", { question: q.question })}
                value={otherText}
                onChange={(e) => setOtherText(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    pick(qi, otherText);
                  } else if (e.key === "Escape") {
                    // Échap ferme le champ, pas la conversation.
                    e.stopPropagation();
                    setOther(null);
                  }
                }}
              />
            )}
          </fieldset>
        );
      })}
      {multi && (
        <div>
          <Button
            variant="secondary"
            disabled={disabled}
            onClick={() => onSend(answerPrompt(prompt, questions, answers))}
          >
            {t("agentSidebar.questionSend")}
          </Button>
        </div>
      )}
    </div>
  );
}
