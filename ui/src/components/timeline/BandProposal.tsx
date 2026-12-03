import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { formatCombo, shortcutFor } from "../../actions/shortcuts";
import {
  activeCommands,
  applyProposal,
  cancelProposal,
  proposalBarStore,
  useProposal,
} from "../../project/proposal";
import { summarizeCommands } from "../ai/summary";
import { formatDuration } from "../export/exportStore";
import { BobIcon, CloseIcon } from "../ui/icons";
import { Tooltip } from "../ui/Tooltip";
import { removedSeconds } from "./proposalPreview";

/** Demi-largeur gardée pour que la pastille reste dans la bande. */
const HALF = 150;

/**
 * Proposition de Bob dans la bande (Scène, 0.6.1) : les zones sont hachurées sur la bande
 * (`bandDraw.ts`), une pastille « 3 changements · 4,1 s  ⌘↵ Retirer » se pose juste après la
 * dernière. Même logique que la barre des Pistes (`ProposalFloat`) : `project/proposal.ts`
 * applique ou refuse, rien d'autre. La revue un par un et l'avant / après restent aux Pistes.
 */
export function BandProposal({
  cuts,
  x,
  width,
  top,
}: {
  cuts: readonly { start: number; end: number }[];
  x: (seconds: number) => number;
  width: number;
  top: number;
}) {
  const { t } = useTranslation();
  const proposal = useProposal();
  const shown = proposal !== null;

  // Tant que la pastille est là, la conversation de Bob ne répète pas Appliquer / Annuler.
  useEffect(() => {
    if (!shown) return;
    proposalBarStore.set((n) => n + 1);
    return () => proposalBarStore.set((n) => n - 1);
  }, [shown]);

  if (!proposal || width <= 0) return null;
  const count = activeCommands(proposal).length;
  const gain = cuts.length > 0 ? removedSeconds([...cuts]) : (proposal.removedSeconds ?? 0);
  const canApply = count > 0 && !proposal.error;
  const last = cuts.reduce((end, c) => Math.max(end, c.end), 0);
  const left = Math.min(
    Math.max(cuts.length > 0 ? x(last) + 12 + HALF : width / 2, HALF),
    width - HALF,
  );
  const combo = shortcutFor("ai.applyProposal");
  return (
    <section
      aria-label={t("proposal.region")}
      className="absolute z-10 flex h-[30px] -translate-x-1/2 items-center gap-2 rounded-full bg-overlay pr-1 pl-2 text-sm text-fg shadow-[var(--shadow-float)]"
      style={{ left, top }}
    >
      <BobIcon size={14} className="shrink-0 text-accent" aria-hidden />
      <span className="tabular max-w-[16rem] truncate" title={proposal.label}>
        {summarizeCommands(activeCommands(proposal)) || t("proposal.count", { count })}
        {gain > 0 && <span className="text-fg-muted"> · {formatDuration(gain)}</span>}
      </span>
      {proposal.another && (
        <button
          type="button"
          onClick={proposal.another}
          className="press flex h-6 items-center rounded-full px-2 text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover hover:text-fg"
        >
          {t("proposal.another")}
        </button>
      )}
      <Tooltip label={t("actions.ai.applyProposal")} actionId="ai.applyProposal">
        <button
          type="button"
          disabled={!canApply}
          onClick={() => void applyProposal()}
          className="press flex h-6 items-center gap-1.5 rounded-full bg-hover px-2 font-medium text-fg transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-pressed disabled:opacity-50"
        >
          {combo && <span className="kbd">{formatCombo(combo)}</span>}
          {cuts.length > 0 ? t("timeline.band.remove") : t("proposal.apply")}
        </button>
      </Tooltip>
      <Tooltip label={t("actions.ai.rejectProposal")} actionId="ai.rejectProposal">
        <button
          type="button"
          aria-label={t("proposal.cancel")}
          onClick={cancelProposal}
          className="press flex size-6 items-center justify-center rounded-full text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover hover:text-fg"
        >
          <CloseIcon size={13} aria-hidden />
        </button>
      </Tooltip>
    </section>
  );
}
