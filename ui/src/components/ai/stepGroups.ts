import type { TaskState } from "../../bindings";
import type { Conversation } from "./conversation";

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
