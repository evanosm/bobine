import { type Command_Deserialize, commands, type Flicks, type Origin } from "../bindings";
import { snapshotClips, startSettle } from "../components/timeline/settle";
import i18n from "../i18n";
import { tellWhenAway } from "../lib/attention";
import { reportIpcError } from "../lib/ipc";
import { notify } from "../lib/notifications";
import { createStore, useStore } from "../lib/store";
import { pref } from "../settings/prefs";
import { run, translateCommandError } from "./dispatch";
import { activeSequence, projectStore } from "./useProject";

/**
 * Transaction PROPOSÉE (suppression des silences, agent IA, client MCP) : affichée en
 * prévisualisation sur la timeline, appliquée seulement si l'utilisateur clique « Appliquer »
 * (knowledge/06 : « l'IA propose, l'utilisateur dispose »). Annuler ne touche à rien.
 */
export type Proposal = {
  /** Libellé de l'historique (déjà traduit). */
  label: string;
  origin: Origin;
  commands: Command_Deserialize[];
  /** Zones retirées, en temps de timeline : hachurées en rouge. */
  cuts: { start: Flicks; end: Flicks }[];
  /** Clips ajoutés ou modifiés : surlignés en bleu (knowledge/11). */
  changed: string[];
  /** Temps gagné / durée totale (suppression des silences), en secondes. */
  removedSeconds: number | null;
  totalSeconds: number | null;
  /** Commandes en langage clair (agent), affichées dans la barre. */
  summary: string[];
  /** « Ajuster » : rouvre les réglages et recalcule sans refaire l'analyse. */
  adjust: (() => void) | null;
  /** « Reformuler » (agent) : rouvre la palette avec la demande, pour la modifier. */
  reformulate?: () => void;
  /** Tokens et coût estimé de la demande (agent), affichés dans la barre. */
  cost?: string;
  /** Les trous se referment avec un ressort une fois appliquée (suppression des silences, V0). */
  settle?: boolean;
  /** Appelé après « Appliquer » ou « Annuler » (l'agent ou le client MCP attendent la réponse). */
  onResolved?: (applied: boolean) => void;
  /**
   * Validation commande par commande (V2) : index des commandes décochées, retirées de la
   * transaction (nouveau dry-run immédiat). « Appliquer » n'applique que les cochées.
   */
  unchecked?: number[];
  /** Le dry-run sans les commandes décochées a échoué (une commande dépendait d'une autre). */
  error?: string | null;
  /** Message de l'agent qui a fait cette proposition (conversation suivie). */
  messageId?: string;
};

export const proposalStore = createStore<Proposal | null>(null);

/** Dernière proposition résolue (`n` change à chaque fois) : la découverte (V9) la suit. */
export const proposalResolvedStore = createStore<{ n: number; applied: boolean }>({
  n: 0,
  applied: false,
});

function resolved(proposal: Proposal, applied: boolean): void {
  proposalResolvedStore.set(({ n }) => ({ n: n + 1, applied }));
  proposal.onResolved?.(applied);
}

/**
 * Clips que l'IA vient de modifier (transaction d'un client MCP, déjà appliquée) : surlignés
 * quelques secondes sur la timeline, comme ceux d'une proposition.
 */
export const aiHighlightStore = createStore<string[]>([]);
let highlightTimer: ReturnType<typeof setTimeout> | undefined;

export function highlightClips(clips: string[], ms = 4000): void {
  clearTimeout(highlightTimer);
  aiHighlightStore.set(clips);
  highlightTimer = setTimeout(() => aiHighlightStore.set([]), ms);
}

/** Proposition en cours d'application : un double-clic ne l'applique pas deux fois. */
let applying: Proposal | null = null;

export function useProposal(): Proposal | null {
  return useStore(proposalStore);
}

/**
 * Ce que montre le viewer pendant qu'une proposition attend : l'image actuelle (`before`) ou
 * l'image telle qu'elle serait une fois appliquée (`after`, `show_in_viewer`, rien n'est écrit).
 */
export const proposalViewStore = createStore<"before" | "after">("before");

/** Barres de proposition affichées (timeline) : sans elle, le panneau de Bob porte Appliquer. */
export const proposalBarStore = createStore(0);

export function propose(proposal: Proposal): void {
  const previous = proposalStore.get();
  // Celle en cours d'application sera résolue par `applyProposal`, pas annulée.
  if (previous && previous !== applying) resolved(previous, false);
  proposalViewStore.set(pref<boolean>("agent.previewInViewer") ? "after" : "before");
  proposalStore.set(proposal);
  // Proposition prête pendant qu'on fait autre chose (US-10.7) : notification du système.
  void tellWhenAway(i18n.t("attention.proposal"), proposal.label);
  // Habitué : une demande de Bob s'applique seule (un Ctrl+Z la défait). Pas les silences,
  // dont la proposition se règle d'abord (`adjust`).
  if (proposal.messageId && !proposal.adjust && pref<boolean>("agent.applyWithoutPreview")) {
    void applyProposal();
  }
}

/** Les commandes cochées, dans l'ordre. */
export function activeCommands(proposal: Proposal): Command_Deserialize[] {
  const off = new Set(proposal.unchecked ?? []);
  return proposal.commands.filter((_, i) => !off.has(i));
}

/**
 * Coche ou décoche une commande : nouveau dry-run immédiat de la transaction sans elle, qui met
 * à jour les clips surlignés. Sans commande cochée, « Appliquer » est désactivé.
 */
export async function toggleCommand(index: number): Promise<void> {
  const proposal = proposalStore.get();
  if (!proposal || index < 0 || index >= proposal.commands.length) return;
  const off = new Set(proposal.unchecked ?? []);
  if (off.has(index)) off.delete(index);
  else off.add(index);
  const next: Proposal = { ...proposal, unchecked: [...off].sort((a, b) => a - b), error: null };
  proposalStore.set(next);
  const list = activeCommands(next);
  if (list.length === 0) {
    proposalStore.set({ ...next, changed: [], cuts: [] });
    return;
  }
  try {
    const diff = await commands.preview({ label: next.label, origin: next.origin, commands: list });
    // Une autre case a pu être cochée entre-temps : seule la dernière version compte.
    if (proposalStore.get() !== next) return;
    proposalStore.set({
      ...next,
      changed: [...diff.added, ...diff.modified],
      cuts: list.flatMap((c) =>
        c.type === "RippleDeleteRange" || c.type === "LiftRange"
          ? [{ start: c.start, end: c.end }]
          : [],
      ),
    });
  } catch (error) {
    if (proposalStore.get() !== next) return;
    proposalStore.set({ ...next, error: translateCommandError(error) });
  }
}

export async function applyProposal(): Promise<void> {
  const proposal = proposalStore.get();
  if (!proposal || applying === proposal) return;
  const list = activeCommands(proposal);
  if (list.length === 0 || proposal.error) return;
  applying = proposal;
  try {
    const before = proposal.settle ? snapshotClips(activeSequence(projectStore.get().project)) : [];
    // Une seule transaction, donc une seule entrée d'historique (un Ctrl+Z).
    const ok = await run(proposal.label, list, undefined, proposal.origin, true);
    if (!ok) return;
    startSettle(before);
    // Une autre proposition (client MCP) a pu arriver pendant l'application : on ne l'efface pas.
    if (proposalStore.get() === proposal) proposalStore.set(null);
    resolved(proposal, true);
  } finally {
    applying = null;
  }
}

export function cancelProposal(): void {
  const proposal = proposalStore.get();
  proposalStore.set(null);
  if (proposal) resolved(proposal, false);
}

let guarding = false;
/** Le viewer montre l'état proposé : à rendre au projet quand ce n'est plus le cas. */
let viewerShowsProposal = false;

/** Aligne le viewer sur la bascule Avant / Après de la proposition en cours. */
function syncViewer(): void {
  const proposal = proposalStore.get();
  const list = proposal ? activeCommands(proposal) : [];
  if (proposal && !proposal.error && list.length > 0 && proposalViewStore.get() === "after") {
    viewerShowsProposal = true;
    void commands
      .showInViewer({ label: proposal.label, origin: proposal.origin, commands: list })
      .catch(() => {
        viewerShowsProposal = false;
      });
  } else if (viewerShowsProposal) {
    viewerShowsProposal = false;
    void commands.showInViewer(null).catch(reportIpcError);
  }
}

/**
 * Une proposition est calculée sur l'état du projet au moment de l'aperçu (les coupes des
 * silences sont des plages de temps). Si le projet change entre-temps (geste à la main, Ctrl+Z,
 * client MCP), elle viserait autre chose : on l'annule et on le dit (audit agent-2).
 */
export function startProposalGuard(): void {
  if (guarding) return;
  guarding = true;
  proposalStore.subscribe(syncViewer);
  proposalViewStore.subscribe(syncViewer);
  let project = projectStore.get().project;
  projectStore.subscribe(() => {
    const next = projectStore.get().project;
    if (next === project) return;
    project = next;
    const pending = proposalStore.get();
    if (!pending || applying === pending) return;
    cancelProposal();
    notify("info", i18n.t("proposal.outdated"));
  });
}
