import type { TaskState } from "../../bindings";
import type { Conversation } from "./conversation";

/**
 * Étapes de Bob sous un message (2026-12-01) : les étapes CONSÉCUTIVES du même outil tiennent en
 * une ligne avec un compteur (« lit la transcription (5) »), et au-delà de `FOLD_AFTER` lignes la
 * liste se replie en un résumé (« 7 étapes ») qu'on déplie au clic. Fonctions pures, testées.
 */

/** Une étape terminée, telle que la conversation la garde. */
export type StepLike = { tool: string; ok: boolean; waiting?: boolean | undefined };

/**
 * `waiting` : rien trouvé parce que le média n'est pas encore transcrit (état neutre) ;
 * `failed` : une vraie erreur (rouge d'alerte).
 */
export type StepState = "ok" | "waiting" | "failed";

export type StepGroup = { tool: string; count: number; state: StepState };

/** Lignes montrées sans repli. */
export const FOLD_AFTER = 3;

function stateOf(step: StepLike): StepState {
  if (step.ok) return "ok";
  return step.waiting ? "waiting" : "failed";
}

/** La plus grave des deux : une erreur l'emporte sur l'attente, l'attente sur la réussite. */
function worst(a: StepState, b: StepState): StepState {
  if (a === "failed" || b === "failed") return "failed";
  if (a === "waiting" || b === "waiting") return "waiting";
  return "ok";
}

/** Regroupe les étapes consécutives du même outil, dans l'ordre. */
export function groupSteps(steps: readonly StepLike[]): StepGroup[] {
  const groups: StepGroup[] = [];
  for (const step of steps) {
    const last = groups.at(-1);
    if (last && last.tool === step.tool) {
      last.count += 1;
      last.state = worst(last.state, stateOf(step));
    } else {
      groups.push({ tool: step.tool, count: 1, state: stateOf(step) });
    }
  }
  return groups;
}

/**
 * Ce qu'on montre des étapes : `summary` = nombre d'étapes du résumé replié (`null` : liste
 * courte, pas de résumé), `lines` = lignes visibles. Repliée (par défaut, pendant le travail
 * comme une fois la réponse arrivée), la liste ne montre que le résumé : l'étape en cours
 * s'affiche dessous, à part.
 */
export function foldSteps(
  steps: readonly StepLike[],
  expanded: boolean,
): { summary: number | null; lines: StepGroup[] } {
  const groups = groupSteps(steps);
  if (groups.length <= FOLD_AFTER) return { summary: null, lines: groups };
  return { summary: steps.length, lines: expanded ? groups : [] };
}

/** Un média que Bob n'a pas pu lire faute de transcript, et où en est sa transcription. */
export type TranscriptOffer = {
  media: string;
  name: string;
  state: "todo" | "running" | "done";
};

/** État des boutons « Transcrire » d'un message, d'après les tâches de transcription. */
export function transcriptOffers(
  ids: readonly string[],
  statuses: Readonly<Record<string, TaskState>>,
  nameOf: (id: string) => string,
): TranscriptOffer[] {
  return ids.map((media) => {
    const task = statuses[media]?.state;
    const state =
      task === "ready" ? "done" : task === "running" || task === "pending" ? "running" : "todo";
    return { media, name: nameOf(media), state };
  });
}

/**
 * « Reprendre ma demande » : tous les médias sont transcrits, c'est le dernier message et Bob
 * ne travaille pas.
 */
export function canResume(
  offers: readonly TranscriptOffer[],
  isLast: boolean,
  running: boolean,
): boolean {
  return offers.length > 0 && isLast && !running && offers.every((o) => o.state === "done");
}

/** Début de `video::UNAVAILABLE` (Rust) : Bob a voulu regarder une vidéo sans l'accord. */
const VIDEO_UNAVAILABLE = "the video model is not available here";

/**
 * Le premier message de Bob qui a buté sur l'accord vidéo : on le rappelle là, une seule fois
 * par conversation, sans insister (demande de l'utilisateur du 2026-12-02).
 */
export function videoHintFor(conversation: Conversation): string | null {
  const first = conversation.messages.find(
    (m) => m.role === "agent" && m.steps.some((s) => s.result.startsWith(VIDEO_UNAVAILABLE)),
  );
  return first?.id ?? null;
}
