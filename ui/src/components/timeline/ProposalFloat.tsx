import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Command_Deserialize, Rational } from "../../bindings";
import { useStore } from "../../lib/store";
import { seekTo } from "../../project/playhead";
import {
  activeCommands,
  applyProposal,
  cancelProposal,
  type Proposal,
  proposalBarStore,
  proposalViewStore,
  toggleCommand,
  useProposal,
} from "../../project/proposal";
import { projectStore } from "../../project/useProject";
import { flicksToSeconds, formatTimecode } from "../../time";
import { commandTarget } from "../ai/commandTargets";
import { formatDuration } from "../export/exportStore";
import { Button } from "../ui/Button";
import { AdjustIcon, ChatIcon, CheckIcon, CloseIcon, ListIcon, SparklesIcon } from "../ui/icons";
import { Segmented } from "../ui/Segmented";
import { Tooltip } from "../ui/Tooltip";
import { removedSeconds } from "./proposalPreview";

/**
 * Barre flottante d'une proposition de l'IA (refonte, lot 3) : les changements sont déjà
 * dessinés en hachures sur la timeline ; la barre dit combien, ce qu'on gagne, et propose
 * Annuler, « Un par un » (revue changement par changement), « Avant / Après » (le viewer montre
 * le résultat) et Appliquer. Un seul raccourci, déclaré au registre : Échap refuse, ⌘↵ applique.
 * Tout passe par `project/proposal.ts` : rien n'est appliqué sans « Appliquer ».
 */
export function ProposalFloat({ fps }: { fps: Rational }) {
  const { t } = useTranslation();
  const proposal = useProposal();
  /** Changement passé en revue (« Un par un »), sinon `null`. */
  const [review, setReview] = useState<number | null>(null);
  const commands = proposal?.commands;
  const view = useStore(proposalViewStore);

  // Nouvelle proposition : on repart de la vue d'ensemble.
  // biome-ignore lint/correctness/useExhaustiveDependencies: on ne réagit qu'au changement de commandes
  useEffect(() => setReview(null), [commands]);

  const canApply = proposal !== null && activeCommands(proposal).length > 0 && !proposal.error;

  // Tant que cette barre est affichée, le panneau de Bob ne répète pas Appliquer / Annuler.
  useEffect(() => {
    proposalBarStore.set((n) => n + 1);
    return () => proposalBarStore.set((n) => n - 1);
  }, []);

  if (!proposal) return null;
  const active = activeCommands(proposal).length;
  const gain =
    proposal.cuts.length > 0
      ? removedSeconds(
          proposal.cuts.map((c) => ({
            start: flicksToSeconds(c.start),
            end: flicksToSeconds(c.end),
          })),
        )
      : (proposal.removedSeconds ?? 0);

  const show = (index: number) => {
    setReview(index);
    const command = proposal.commands[index];
    if (!command) return;
    const target = commandTarget(command, projectStore.get().project);
    if (target.time !== null) seekTo(flicksToSeconds(target.time));
  };
  const next = (index: number) => {
    if (index + 1 < proposal.commands.length) show(index + 1);
    else setReview(null);
  };
  const skipped = new Set(proposal.unchecked ?? []);

  return (
    <section
      aria-label={t("proposal.region")}
      className="float-in pointer-events-auto flex max-w-[calc(100%-2rem)] items-center gap-2 rounded-xl bg-overlay/95 py-1.5 pr-1.5 pl-3 text-sm shadow-[var(--shadow-float)] backdrop-blur-xl backdrop-saturate-150"
    >
      <span className="ai-gradient flex h-5 w-5 shrink-0 items-center justify-center rounded-sm text-white">
        <SparklesIcon size={13} aria-hidden />
      </span>
      {review === null ? (
        <>
          <span className="tabular min-w-0 truncate font-medium text-fg" title={proposal.label}>
            {t("proposal.count", { count: active })}
            {gain > 0 && (
              <span className="text-fg-muted">
                {" · "}
                {t("proposal.gain", { duration: formatDuration(gain) })}
              </span>
            )}
          </span>
          {proposal.cost && (
            <span className="tabular shrink-0 text-2xs text-fg-subtle">{proposal.cost}</span>
          )}
          {proposal.error && (
            <span className="min-w-0 truncate text-2xs text-danger">{proposal.error}</span>
          )}
          <Segmented
            size="sm"
            label={t("proposal.viewLabel")}
            value={view}
            onChange={(next) => proposalViewStore.set(next)}
            options={[
              { value: "before", label: t("proposal.before") },
              { value: "after", label: t("proposal.after") },
            ]}
          />
          {proposal.adjust && (
            <Button variant="ghost" icon={AdjustIcon} onClick={proposal.adjust}>
              {t("proposal.adjust")}
            </Button>
          )}
          {proposal.reformulate && (
            <Button
              variant="ghost"
              icon={ChatIcon}
              onClick={() => {
                const reformulate = proposal.reformulate;
                cancelProposal();
                reformulate?.();
              }}
            >
              {t("proposal.reformulate")}
            </Button>
          )}
          <Tooltip label={t("actions.ai.rejectProposal")} actionId="ai.rejectProposal">
            <Button variant="ghost" icon={CloseIcon} onClick={cancelProposal}>
              {t("proposal.cancel")}
            </Button>
          </Tooltip>
          {proposal.commands.length > 1 && (
            <Button variant="secondary" icon={ListIcon} onClick={() => show(0)}>
              {t("proposal.oneByOne")}
            </Button>
          )}
          <Tooltip label={t("actions.ai.applyProposal")} actionId="ai.applyProposal">
            <Button
              variant="primary"
              icon={CheckIcon}
              data-tour="proposal-apply"
              disabled={!canApply}
              onClick={() => void applyProposal()}
            >
              {t("proposal.apply")}
            </Button>
          </Tooltip>
        </>
      ) : (
        <>
          <span className="tabular shrink-0 text-fg-muted">
            {t("proposal.step", { n: review + 1, total: proposal.commands.length })}
          </span>
          <span
            className={`min-w-0 flex-1 truncate ${skipped.has(review) ? "text-fg-subtle line-through" : "text-fg"}`}
          >
            {stepLabel(proposal, review, fps)}
          </span>
          <Button
            variant="ghost"
            onClick={() => {
              // Ignorer = décocher la commande (nouveau dry-run de `proposal.ts`).
              if (!skipped.has(review)) void toggleCommand(review);
              next(review);
            }}
          >
            {t("proposal.skip")}
          </Button>
          <Button
            variant="secondary"
            icon={CheckIcon}
            onClick={() => {
              if (skipped.has(review)) void toggleCommand(review);
              next(review);
            }}
          >
            {t("proposal.keep")}
          </Button>
          <Button variant="ghost" onClick={() => setReview(null)}>
            {t("proposal.endReview")}
          </Button>
        </>
      )}
    </section>
  );
}

/** Ce que fait le changement n° `index` : la phrase de l'agent, sinon la plage retirée. */
function stepLabel(proposal: Proposal, index: number, fps: Rational): string {
  const summary = proposal.summary.length === proposal.commands.length ? proposal.summary : [];
  const line = summary[index];
  if (line) return line;
  const command: Command_Deserialize | undefined = proposal.commands[index];
  if (command && (command.type === "RippleDeleteRange" || command.type === "LiftRange")) {
    return `${formatTimecode(flicksToSeconds(command.start), fps)} → ${formatTimecode(
      flicksToSeconds(command.end),
      fps,
    )}`;
  }
  return proposal.label;
}
