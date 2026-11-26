import { commands, events, type VoiceFailure } from "../../bindings";
import i18n, { tk } from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { createStore } from "../../lib/store";
import { ensureWhisperModel } from "./models";

/**
 * Dictée à l'agent (V2, knowledge/12 « Voix ») côté UI. Le micro est ouvert par Rust
 * SEULEMENT pendant l'écoute ; la transcription est locale (whisper.cpp) et le texte arrive
 * dans le champ de l'agent, éditable avant l'envoi (envoi automatique en option). Échap annule.
 */
export type VoiceStatus = "idle" | "listening" | "transcribing";

export type VoiceState = {
  status: VoiceStatus;
  /** Mains libres (double appui) : l'écoute dure jusqu'à Échap ou un nouvel appui. */
  handsFree: boolean;
  /** Niveau du micro dans [0, 1] (vumètre du bouton agent). */
  level: number;
};

export const voiceStore = createStore<VoiceState>({ status: "idle", handsFree: false, level: 0 });

function isVoiceFailure(error: unknown): error is VoiceFailure {
  return typeof error === "object" && error !== null && "code" in error && "detail" in error;
}

function report(error: unknown): void {
  if (isVoiceFailure(error) && error.code === "missing_model") {
    // Premier usage : on propose le modèle (taille affichée) ; la dictée marchera ensuite.
    notify("info", tk("voice.missingModel"));
    void ensureWhisperModel();
    return;
  }
  const code = isVoiceFailure(error) ? error.code : "failed";
  notify("error", tk(`voice.errors.${code}`));
}

export async function startVoice(handsFree: boolean): Promise<void> {
  if (voiceStore.get().status !== "idle") return;
  voiceStore.set({ status: "listening", handsFree, level: 0 });
  try {
    await commands.startListening();
  } catch (error) {
    voiceStore.set({ status: "idle", handsFree: false, level: 0 });
    report(error);
  }
}

/** Fin de l'écoute : le texte transcrit, ou `null` (rien entendu, erreur, annulé). */
export async function stopVoice(): Promise<string | null> {
  if (voiceStore.get().status !== "listening") return null;
  voiceStore.set({ status: "transcribing", handsFree: false, level: 0 });
  try {
    const text = await commands.stopListening(i18n.language);
    return text.trim() || null;
  } catch (error) {
    report(error);
    return null;
  } finally {
    voiceStore.set({ status: "idle", handsFree: false, level: 0 });
  }
}

/** Échap : le micro se ferme, rien n'est transcrit. */
export function cancelVoice(): void {
  if (voiceStore.get().status === "idle") return;
  voiceStore.set({ status: "idle", handsFree: false, level: 0 });
  void commands.cancelListening().catch(reportIpcError);
}

let started = false;

/** Vumètre : niveaux envoyés par Rust pendant l'écoute seulement. */
export function startVoiceSync(): void {
  if (started) return;
  started = true;
  void events.voiceLevel.listen((e) => {
    if (voiceStore.get().status === "listening")
      voiceStore.set((s) => ({ ...s, level: e.payload.level ?? 0 }));
  });
}
