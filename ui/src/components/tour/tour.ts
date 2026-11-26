import { commands } from "../../bindings";
import i18n from "../../i18n";
import { holdNotices, notify } from "../../lib/notifications";
import { createStore } from "../../lib/store";
import { mediaOf } from "../../project/clipSource";
import { proposalResolvedStore, proposalStore } from "../../project/proposal";
import { activeSequence, projectStore } from "../../project/useProject";
import { selectClips } from "../../state/selection";
import { agentAccess } from "../ai/agentAccess";
import { computeSilencePlan } from "../ai/silences";
import { exportStatusStore } from "../export/exportStore";
import { markTourSeen } from "./onboarding";
import { advance, startState, type TourEvent, type TourState } from "./steps";

/**
 * Découverte en cours (V9) : l'étape (`steps.ts`) et le média de l'interview, dont les clips
 * sont visés par la suppression des silences (la musique n'a pas de parole à garder).
 */
export type Tour = TourState & { interview: string | null };

export const tourStore = createStore<Tour | null>(null);

/** L'invite discrète « Essayer avec Bob » est affichée (`TourInvite`, audit P0-1). */
export const tourInviteStore = createStore(false);
// Une seule carte en bas à la fois : les messages attendent tant que l'invitation est visible.
tourInviteStore.subscribe(() => holdNotices(tourInviteStore.get()));

/**
 * L'agent peut répondre : compte connecté (la découverte
 * coûte alors une demande, sur les 15 offertes). Sinon, parcours à la main.
 */
function agentReady(): boolean {
  return agentAccess() === "credits";
}

/**
 * Lance la découverte (menu Aide) sur le projet ouvert : il faut au moins un clip avec du son,
 * dont on retirera les silences. Le projet d'exemple a été retiré le 2026-11-23.
 */
export function startTour(): void {
  const sequence = activeSequence(projectStore.get().project);
  const talking = sequence?.tracks
    .filter((track) => track.kind === "audio")
    .flatMap((track) => track.clips)
    .map(mediaOf)
    .find((id) => id != null);
  if (!talking) {
    notify("info", i18n.t("tour.needMedia"));
    return;
  }
  tourStore.set({ ...startState(agentReady() ? "agent" : "manual"), interview: talking });
}

/** Passer, ou Terminer à la dernière étape : la découverte ne revient que par le menu Aide. */
export function endTour(): void {
  tourStore.set(null);
  markTourSeen();
}

export function sendTourEvent(event: TourEvent): void {
  const tour = tourStore.get();
  if (!tour) return;
  const next = advance(tour, event);
  if (next !== tour) tourStore.set({ ...next, interview: tour.interview });
}

/** Clips de l'interview dans la séquence active (vidéo et son liés). */
function interviewClips(interview: string | null): string[] {
  const sequence = activeSequence(projectStore.get().project);
  if (!sequence || !interview) return [];
  return sequence.tracks.flatMap((track) =>
    track.clips.filter((clip) => mediaOf(clip) === interview).map((clip) => clip.id),
  );
}

/** Action de l'étape 1 sans agent : les silences de l'interview, réglages par défaut. */
export async function tourRemoveSilences(): Promise<void> {
  const clips = interviewClips(tourStore.get()?.interview ?? null);
  if (clips.length > 0) selectClips(clips);
  await computeSilencePlan(await commands.defaultSilenceParams(i18n.language));
}

let started = false;

/** Suit ce que fait l'utilisateur pour franchir les étapes (à appeler une fois au lancement). */
export function startTourSync(): void {
  if (started) return;
  started = true;
  proposalStore.subscribe(() => {
    if (proposalStore.get()) sendTourEvent({ type: "proposalShown" });
  });
  proposalResolvedStore.subscribe(() =>
    sendTourEvent({ type: "proposalResolved", applied: proposalResolvedStore.get().applied }),
  );
  let canRedo = false;
  projectStore.subscribe(() => {
    const status = projectStore.get().status;
    if (!status) return;
    if (!canRedo && status.can_redo) sendTourEvent({ type: "undone" });
    if (canRedo && !status.can_redo && status.can_undo) sendTourEvent({ type: "redone" });
    canRedo = status.can_redo;
  });
  exportStatusStore.subscribe(() => {
    if (exportStatusStore.get()?.state === "done") sendTourEvent({ type: "exported" });
  });
}
