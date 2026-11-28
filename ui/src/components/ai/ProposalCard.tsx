import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { BobIcon, ChevronRightIcon } from "../ui/icons";
import { Tooltip } from "../ui/Tooltip";
import type { AgentAction, AgentView } from "./agentView";
import { ProposalCommands } from "./ProposalCommands";

/**
 * Proposition de Bob dans sa conversation (Scène, 0.6.3) : même langage que la carte d'un agent
 * externe. Le titre, le bilan en une ligne, le détail commande par commande à la demande
 * (cochable), puis Annuler / Appliquer. Sans timeline visible (autre layout, fenêtre détachée),
 * les boutons sont ici ; sinon c'est la barre de la timeline qui applique.
 */
export function ProposalCard({
  proposal,
  cursorStep,
  replaying,
  showButtons,
  act,
}: {
  proposal: NonNullable<AgentView["proposal"]>;
  cursorStep: number | null;
  replaying: boolean;
  showButtons: boolean;
  act: (action: AgentAction) => void;
}) {
  const { t } = useTranslation();
  // Quelques commandes : le détail s'ouvre seul ; au-delà, à la demande.
  const [open, setOpen] = useState(proposal.lines.length <= 3);
  return (
    <section
      aria-label={t("agentSidebar.proposal")}
      className="float-in mx-3 mb-3 flex max-h-72 shrink-0 flex-col gap-2 overflow-y-auto rounded-lg bg-overlay p-3 shadow-[var(--shadow-float)]"
    >
      <header className="flex items-start gap-2">
        <BobIcon size={14} className="mt-0.5 shrink-0 text-accent" aria-hidden />
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="text-sm leading-snug font-medium text-fg">{proposal.label}</span>
          {proposal.headline && <span className="text-xs text-fg-muted">{proposal.headline}</span>}
        </div>
      </header>
      {proposal.lines.length > 0 && (
        <>
          <button
            type="button"
            aria-expanded={open}
            onClick={() => setOpen((v) => !v)}
            className="press -ml-1 flex h-6 w-fit items-center gap-0.5 rounded-md px-1 text-2xs text-fg-muted hover:text-fg"
          >
            <ChevronRightIcon
              size={12}
              aria-hidden
              className="transition-transform duration-(--dur-fast) ease-(--ease-out) data-[open=true]:rotate-90"
              data-open={open}
            />
            {t("mcpActivity.detail")}
          </button>
          {open && (
            <ProposalCommands
              lines={proposal.lines}
              unchecked={proposal.unchecked}
              activeStep={cursorStep}
              onToggle={(index) => act({ type: "toggle", index })}
              onFocus={(index) => act({ type: "focusCommand", index })}
            />
          )}
        </>
      )}
      {proposal.error && <p className="text-2xs text-danger">{proposal.error}</p>}
      {/* Une seule barre d'Appliquer : celle de la timeline, sauf sans timeline visible. */}
      <div className="flex items-center justify-end gap-2 empty:hidden">
        {replaying && (
          <Button variant="ghost" onClick={() => act({ type: "skipReplay" })}>
            {t("agentCursor.skip")}
          </Button>
        )}
        {showButtons && (
          <>
            <Tooltip label={t("actions.ai.rejectProposal")} actionId="ai.rejectProposal">
              <Button variant="secondary" onClick={() => act({ type: "cancelProposal" })}>
                {t("proposal.cancel")}
              </Button>
            </Tooltip>
            <Tooltip label={t("actions.ai.applyProposal")} actionId="ai.applyProposal">
              <Button
                variant="primary"
                disabled={!proposal.canApply}
                onClick={() => act({ type: "apply" })}
              >
                {t("proposal.apply")}
              </Button>
            </Tooltip>
          </>
        )}
      </div>
    </section>
  );
}
