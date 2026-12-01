import type { Command_Deserialize, PreviewDiff } from "../../bindings";
import { createStore } from "../../lib/store";
import { run, undo } from "../../project/dispatch";
import { highlightClips } from "../../project/proposal";
import { projectStore } from "../../project/useProject";
import { flicksToSeconds } from "../../time";
import { summarizeCommands } from "./summary";

/**
 * Les propositions de Bob s'appliquent d'office (2026-12-01, décision de l'utilisateur), comme
 * celles d'un client MCP : UNE transaction, donc un seul pas d'historique, puis une barre « fait »
 * avec le bilan, « Annuler » (défait ce pas, comme Ctrl+Z) et « Redemander autrement ». La barre
 * s'efface d'elle-même quand l'utilisateur continue à monter ou après `VISIBLE_MS` (en pause au
 * survol, compté par `BobDoneBar`). Tant que personne n'a touché au projet depuis, le pas de Bob
 * reste annulable depuis la conversation (`bobLastStepStore`), même barre partie.
 */
export type BobDone = {
  /** Message de Bob qui a fait la modification. */
  messageId: string;
  label: string;
  /** Bilan en une phrase (`summary.ts`). */
  headline: string;
  /** Durée retirée de la séquence, en secondes (0 si elle n'a pas raccourci). */
  gainSeconds: number;
  cost: string | null;
  state: "applied" | "undone";
  /** Sortie en cours : la barre s'efface avant d'être retirée. */
  leaving: boolean;
};

export type DoneStatus = "applied" | "cancelled";

/** La barre « fait » affichée, ou `null`. */
export const bobDoneStore = createStore<BobDone | null>(null);

/** Message de Bob dont le pas est encore le dernier du projet (annulable), ou `null`. */
export const bobLastStepStore = createStore<string | null>(null);

/** Temps d'affichage de la barre, en pause au survol. */
export const VISIBLE_MS = 8000;
/** « Annulé » reste lisible ce temps-là avant que la barre s'efface. */
export const UNDONE_MS = 2500;
/** Sortie de la barre (`--dur-base`) avant son retrait du magasin. */
export const LEAVE_MS = 200;

/** Le dernier pas de Bob et ce qu'on peut en faire (hors magasin : la vue reste sérialisable). */
let last: {
  messageId: string;
  onStatus: (status: DoneStatus) => void;
  reformulate: () => void;
} | null = null;
/** Séquences vues en dernier : un nouveau tableau = une nouvelle modification du projet. */
let seen: unknown;
/** Notre propre transaction (ou annulation) n'est pas encore arrivée : ne pas la prendre pour un geste. */
let ignoreNext = false;
let watching = false;
let leaveTimer: ReturnType<typeof setTimeout> | undefined;
let undoneTimer: ReturnType<typeof setTimeout> | undefined;

function sequences(): unknown {
  return projectStore.get().project?.sequences;
}

function forgetLastStep(): void {
  last = null;
  bobLastStepStore.set(null);
}

/** L'utilisateur continue à monter : le pas de Bob n'est plus le dernier, la barre s'en va. */
function watchProject(): void {
  if (watching) return;
  watching = true;
  projectStore.subscribe(() => {
    const now = sequences();
    if (now === seen) return;
    seen = now;
    if (ignoreNext) {
      ignoreNext = false;
      return;
    }
    if (last) forgetLastStep();
    dismissBobDone();
  });
}

/** Après notre propre changement : la publication du projet a pu arriver ou non. */
function expectOwnChange(before: unknown): void {
  const now = sequences();
  ignoreNext = now === before;
  seen = now;
}

/**
 * Applique tout de suite la proposition de Bob, en une transaction (libellé lisible), et montre
 * la barre « fait ». `false` si le moteur l'a refusée (l'erreur est déjà notifiée par `run`).
 */
export async function applyAgentProposal(options: {
  messageId: string;
  label: string;
  list: Command_Deserialize[];
  diff: PreviewDiff;
  cost?: string | undefined;
  onStatus: (status: DoneStatus) => void;
  reformulate: () => void;
}): Promise<boolean> {
  watchProject();
  const before = sequences();
  // Une barre précédente part sans attendre : celle-ci la remplace.
  clearTimeout(leaveTimer);
  clearTimeout(undoneTimer);
  bobDoneStore.set(null);
  const ok = await run(options.label, options.list, undefined, "ai", true);
  if (!ok) return false;
  expectOwnChange(before);
  const { diff } = options;
  highlightClips([...diff.added, ...diff.modified]);
  const shorter = flicksToSeconds(diff.duration_before) - flicksToSeconds(diff.duration_after);
  last = {
    messageId: options.messageId,
    onStatus: options.onStatus,
    reformulate: options.reformulate,
  };
  bobLastStepStore.set(options.messageId);
  bobDoneStore.set({
    messageId: options.messageId,
    label: options.label,
    headline: summarizeCommands(options.list),
    gainSeconds: Math.max(shorter, 0),
    cost: options.cost ?? null,
    state: "applied",
    leaving: false,
  });
  options.onStatus("applied");
  return true;
}

/**
 * « Annuler » : défait le pas de Bob (un Ctrl+Z ; tout autre geste l'aurait oublié, donc c'est
 * toujours le dernier), puis la barre dit « Annulé » un instant.
 */
export async function undoBobDone(): Promise<boolean> {
  const step = last;
  if (!step) return false;
  forgetLastStep();
  const before = sequences();
  await undo();
  expectOwnChange(before);
  step.onStatus("cancelled");
  const done = bobDoneStore.get();
  if (done?.messageId === step.messageId && !done.leaving) {
    bobDoneStore.set({ ...done, state: "undone" });
    clearTimeout(undoneTimer);
    undoneTimer = setTimeout(dismissBobDone, UNDONE_MS);
  }
  return true;
}

/** « Redemander autrement » : défait le pas et rouvre la demande pour la reformuler. */
export async function askAgain(): Promise<void> {
  const reformulate = last?.reformulate;
  await undoBobDone();
  reformulate?.();
}

/** Ferme la barre : elle s'efface en ease-out, puis le magasin la retire. */
export function dismissBobDone(): void {
  const done = bobDoneStore.get();
  if (!done || done.leaving) return;
  bobDoneStore.set({ ...done, leaving: true });
  clearTimeout(leaveTimer);
  leaveTimer = setTimeout(() => {
    if (bobDoneStore.get()?.leaving) bobDoneStore.set(null);
  }, LEAVE_MS);
}
