import {
  type Command_Deserialize,
  commands,
  type DerushResult_Serialize as DerushResult,
  type DerushStage,
  events,
  type MediaAsset,
  type TaskState,
} from "../../bindings";
import i18n from "../../i18n";
import { isPanelOpen, openPanel } from "../../layout/store";
import { tellWhenAway } from "../../lib/attention";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { createStore } from "../../lib/store";
import { run } from "../../project/dispatch";
import { closeSource } from "../../project/source";
import { projectStore } from "../../project/useProject";
import { loadUsage } from "../account/account";
import { isTaskFailure, taskFailureText } from "../ai/aiTasks";
import { aiStatusesStore, transcribeAndWait } from "../ai/models";
import { mediaOfProject } from "../media/mediaList";
import { onCurrentMedia } from "./moments";

/**
 * Dérush en tâche de fond (lot D3) : `run_derush` mesure, découpe en moments et trie ; rien n'est
 * appliqué côté Rust. La proposition arrive en APERÇU dans le panneau (les plages telles qu'elles
 * seraient), puis « Appliquer » la pose en UNE transaction (une étape d'annulation).
 */
/** Les étapes de Rust, précédées de la transcription faite par l'UI. */
export type DerushStep = "transcribe" | DerushStage;

export type DerushState =
  | { phase: "idle"; error: string | null }
  | {
      phase: "running";
      stage: DerushStep | null;
      watch: boolean;
      /** Des rushes sont transcrits avant le dérush. */
      transcribe: boolean;
      cancelling: boolean;
    }
  | { phase: "preview"; result: DerushResult };

export const derushStore = createStore<DerushState>({ phase: "idle", error: null });

/**
 * Étapes montrées pendant le dérush, dans l'ordre (`transcribe` seulement si des rushes n'ont pas
 * de transcript, `watch` seulement avec le modèle vidéo).
 */
export function derushStages(watch: boolean, transcribe = false): DerushStep[] {
  const steps: DerushStep[] = watch
    ? ["measure", "watch", "moments", "sort"]
    : ["measure", "moments", "sort"];
  return transcribe ? ["transcribe", ...steps] : steps;
}

/**
 * Les rushes à transcrire avant le dérush : du son, et ni transcript ni transcription finie. Sans
 * les mots, une vidéo parlée n'est qu'un long plan coupé en tranches égales (1 h 20 en tranches
 * de 30 s, 2026-12-04) ; une vidéo sans parole donne un transcript vide, sans dommage.
 */
export function needsTranscript(
  media: readonly MediaAsset[],
  ids: readonly string[],
  statuses: Readonly<Record<string, TaskState>>,
): string[] {
  return ids.filter((id) => {
    const info = media.find((m) => m.id === id)?.info;
    if (!info || info.kind === "image" || info.audio_streams === 0) return false;
    return statuses[id]?.state !== "ready";
  });
}

export async function startDerush(options: {
  media: string[];
  intent: string;
  watch: boolean;
}): Promise<void> {
  if (derushStore.get().phase === "running") return;
  const missing = needsTranscript(
    mediaOfProject(projectStore.get().project),
    options.media,
    aiStatusesStore.get(),
  );
  derushStore.set({
    phase: "running",
    stage: missing.length > 0 ? "transcribe" : null,
    watch: options.watch,
    transcribe: missing.length > 0,
    cancelling: false,
  });
  // Une à une : une seule transcription tourne à la fois. Une transcription ratée ou refusée
  // n'arrête pas le dérush (l'image et le son restent mesurés).
  for (const media of missing) {
    if (isCancelling()) break;
    await transcribeAndWait(media);
  }
  if (isCancelling()) {
    derushStore.set({ phase: "idle", error: null });
    return;
  }
  const stop = await events.derushProgressEvent
    .listen((e) => {
      const state = derushStore.get();
      if (state.phase === "running") derushStore.set({ ...state, stage: e.payload.stage });
    })
    .catch(() => null);
  try {
    const result = await commands.runDerush({
      media: options.media,
      intent: options.intent.trim(),
      watch: options.watch,
      language: i18n.language,
    });
    derushStore.set({ phase: "preview", result });
    if (!isPanelOpen("derush")) {
      notify("info", i18n.t("derush.ready"), {
        label: i18n.t("derush.show"),
        run: () => openPanel("derush"),
      });
    }
    void tellWhenAway(i18n.t("derush.ready"), result.summary);
  } catch (error) {
    const cancelled = isTaskFailure(error) && error.code === "cancelled";
    derushStore.set({ phase: "idle", error: cancelled ? null : taskFailureText(error, "derush") });
  } finally {
    stop?.();
    // Le solde a bougé : le panneau de Bob et le compte le relisent.
    void loadUsage();
  }
}

export function cancelDerush(): void {
  const state = derushStore.get();
  if (state.phase !== "running" || state.cancelling) return;
  derushStore.set({ ...state, cancelling: true });
  if (state.stage === "transcribe") void commands.cancelTranscription().catch(reportIpcError);
  else void commands.cancelDerush().catch(reportIpcError);
}

function isCancelling(): boolean {
  const state = derushStore.get();
  return state.phase === "running" && state.cancelling;
}

/** Commandes de la proposition en aperçu (le même type que celles de Bob). */
export function previewCommands(state: DerushState): Command_Deserialize[] {
  return state.phase === "preview" ? state.result.proposal.transaction.commands : [];
}

/** Pose les plages proposées : une transaction, un Ctrl+Z. */
export async function applyDerush(): Promise<void> {
  const state = derushStore.get();
  if (state.phase !== "preview") return;
  const label = state.result.proposal.transaction.label || i18n.t("derush.historyLabel");
  const now = mediaOfProject(projectStore.get().project);
  const ok = await run(label, onCurrentMedia(now, previewCommands(state)), undefined, "ai", true);
  if (ok) derushStore.set({ phase: "idle", error: null });
}

export function dismissDerush(): void {
  derushStore.set({ phase: "idle", error: null });
}

/**
 * « Créer la sélection » : la séquence « Sélection » des moments gardés, bout à bout, avec un
 * marqueur de plage par moment. Appliquée tout de suite (un Ctrl+Z), puis montrée.
 */
export async function createSelection(media: string[]): Promise<boolean> {
  const name = i18n.t("derush.selectionName");
  try {
    const proposal = await commands.derushSelection(media, name);
    const ok = await run(
      proposal.transaction.label || name,
      proposal.transaction.commands,
      undefined,
      "ai",
      true,
    );
    // La nouvelle séquence est active : le viewer quitte le rush pour la montrer.
    if (ok) closeSource();
    return ok;
  } catch (error) {
    notify("error", taskFailureText(error, "derush"));
    return false;
  }
}
