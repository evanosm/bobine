import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { tk } from "../../i18n";
import { notify } from "../../lib/notifications";
import { useStore } from "../../lib/store";
import { accountStore } from "../account/account";
import { AgentGlyph } from "../ai/AgentButton";
import { agentStore } from "../ai/agent";
import { agentAccessOf } from "../ai/agentAccess";
import { runAgentAction } from "../ai/agentView";
import { dismissedSelection } from "../ai/context";
import type { IntentSuggestion } from "./intentSuggestions";

/**
 * « Que veux-tu changer ? » (prototype Propriétés, décision du 2026-11-24 : dans l'Inspector
 * seulement). Une demande part à Bob par le MÊME chemin que la conversation (`runAgentAction`),
 * avec la sélection en puce de contexte ; la réponse est une proposition comme les autres
 * (aperçu, Appliquer / Annuler). Sans compte, le geste mène à la connexion et la demande part
 * à la fin (`pendingAsk`).
 */
export function IntentRow({ suggestions }: { suggestions: IntentSuggestion[] }) {
  const { t } = useTranslation();
  const access = agentAccessOf(useStore(accountStore));
  const running = useStore(agentStore).running;
  const [text, setText] = useState("");
  const unavailable = access === "none";

  const ask = (prompt: string) => {
    const value = prompt.trim();
    if (!value || running) return;
    // Build sans services de compte : on dit pourquoi au lieu de bloquer en silence.
    if (unavailable) {
      notify("info", t("agent.errors.unavailable"));
      return;
    }
    // La sélection est le sujet de la demande : sa puce revient si on l'avait écartée.
    dismissedSelection.set(null);
    runAgentAction({ type: "send", text: value });
    setText("");
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    ask(text);
  };

  return (
    <section aria-label={t("inspector.intent.title")} className="flex flex-col gap-2.5 pb-6">
      <form
        onSubmit={submit}
        className="flex h-row items-center gap-2 rounded-lg bg-field pr-2.5 pl-2 transition-colors duration-(--dur-fast) ease-(--ease-out) focus-within:shadow-[inset_0_0_0_1px_var(--color-accent)] hover:bg-field-hover"
      >
        <AgentGlyph state={running ? "thinking" : "idle"} size="sm" />
        <input
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder={t("inspector.intent.placeholder")}
          aria-label={t("inspector.intent.placeholder")}
          className="min-w-0 flex-1 bg-transparent text-sm text-fg outline-none placeholder:text-fg-subtle "
        />
      </form>
      {running ? (
        <p role="status" className="text-2xs text-fg-muted">
          {t("inspector.intent.thinking")}
        </p>
      ) : (
        suggestions.length > 0 && (
          <div className="flex flex-wrap gap-1.5">
            {suggestions.map((id) => (
              <button
                key={id}
                type="button"
                onClick={() => ask(tk(`inspector.intent.suggestions.${id}`))}
                className="press h-7 rounded-md px-2.5 text-2xs text-fg-muted shadow-[inset_0_0_0_1px_var(--color-border)] transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover hover:text-fg"
              >
                {tk(`inspector.intent.suggestions.${id}`)}
              </button>
            ))}
          </div>
        )
      )}
      {access === "signIn" && (
        <p className="text-2xs text-fg-subtle">{t("inspector.intent.signInHint")}</p>
      )}
    </section>
  );
}
