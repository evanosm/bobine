import {
  type AiMediaStatus,
  commands,
  events,
  type ModelId,
  type ModelInfo,
  type TaskState,
  type TranscribeStage,
} from "../../bindings";
import i18n from "../../i18n";
import { tellWhenAway } from "../../lib/attention";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { createStore } from "../../lib/store";
import { projectStore } from "../../project/useProject";
import { baseName } from "../search/searchIndex";
import { readPreferredLanguage } from "./languages";
import { type Estimate, nextEstimate } from "./transcribeProgress";

/**
 * Modèles locaux et état de l'IA par média. Un modèle Whisper n'est téléchargé qu'après
 * confirmation, avec sa taille affichée (knowledge/06).
 */
export const WHISPER_MODELS: ModelId[] = [
  "whisper_tiny",
  "whisper_base",
  "whisper_small",
  "whisper_medium",
  "whisper_large_turbo",
];

/** Demande de transcription en cours : la fenêtre « Transcrire » (modèle, puis langue). */
export const transcribePrompt = createStore<{ media: string } | null>(null);

const MODEL_KEY = "bobine.transcription.model";

function readPreferredModel(): ModelId | null {
  try {
    const saved = localStorage.getItem(MODEL_KEY);
    return WHISPER_MODELS.find((m) => m === saved) ?? null;
  } catch {
    return null;
  }
}

/** Dernier modèle choisi pour transcrire (`null` : jamais choisi). Réglage de cette machine. */
export const preferredModel = createStore<ModelId | null>(readPreferredModel());

export function setPreferredModel(model: ModelId): void {
  preferredModel.set(model);
  try {
    localStorage.setItem(MODEL_KEY, model);
  } catch {
    // stockage indisponible : le choix vaut pour la session
  }
}

export const modelPrompt = createStore<{
  models: ModelInfo[];
  resolve: (model: ModelId | null) => void;
} | null>(null);
export const downloadsStore = createStore<Partial<Record<ModelId, TaskState>>>({});
export const aiStatusesStore = createStore<Record<string, TaskState>>({});

/** Étape, langue et estimation du temps restant des transcriptions en cours, par média. */
export type TranscribeDetail = {
  stage: TranscribeStage | null;
  language: string | null;
  estimate: Estimate;
};
export const aiDetailsStore = createStore<Record<string, TranscribeDetail>>({});

/** Nom de fichier d'un média du projet ouvert (texte d'une notification). */
function mediaName(id: string): string {
  const path = projectStore.get().project?.media.find((m) => m.id === id)?.path ?? id;
  return baseName(path);
}

let started = false;
export function startAiSync(): void {
  if (started) return;
  started = true;
  const apply = (list: AiMediaStatus[]) => {
    aiStatusesStore.set((current) => {
      const next = { ...current };
      for (const s of list) next[s.media] = s.transcript;
      return next;
    });
    const now = performance.now();
    aiDetailsStore.set((current) => {
      const next = { ...current };
      for (const s of list) {
        if (s.transcript.state !== "running" && s.transcript.state !== "pending") {
          delete next[s.media];
          continue;
        }
        const progress = s.transcript.state === "running" ? (s.transcript.progress ?? 0) : 0;
        next[s.media] = {
          stage: s.stage ?? null,
          language: s.language ?? null,
          estimate: nextEstimate(
            current[s.media]?.estimate ?? null,
            s.stage ?? null,
            progress,
            now,
          ),
        };
      }
      return next;
    });
  };
  void commands.getAiStatuses().then(apply).catch(reportIpcError);
  // Un média importé après le lancement (projet d'exemple, réimport) peut avoir un transcript
  // déjà en cache : on relit les statuts quand la liste des médias change.
  let mediaKey = "";
  projectStore.subscribe(() => {
    const key = (projectStore.get().project?.media ?? []).map((m) => m.id).join("|");
    if (key === mediaKey) return;
    mediaKey = key;
    void commands.getAiStatuses().then(apply).catch(reportIpcError);
  });
  void events.aiStatusChanged.listen((e) => {
    const before = aiStatusesStore.get();
    apply(e.payload.statuses);
    for (const s of e.payload.statuses) {
      // Transcription finie pendant qu'on fait autre chose (US-10.7).
      if (s.transcript.state === "ready" && before[s.media] && before[s.media]?.state !== "ready")
        void tellWhenAway(i18n.t("attention.transcribed"), mediaName(s.media));
      if (s.transcript.state === "failed")
        notify("error", `${i18n.t("transcript.failed")} ${s.transcript.message}`);
    }
  });
  void events.modelDownload.listen((e) => {
    downloadsStore.set((current) => ({ ...current, [e.payload.model]: e.payload.state }));
    // « cancelled » : arrêté par l'utilisateur (`cancel_model_download`), pas une erreur.
    if (e.payload.state.state === "failed" && e.payload.state.message !== "cancelled")
      notify("error", `${i18n.t("models.failed")} ${e.payload.state.message}`);
  });
}

/** Un modèle Whisper installé (le plus précis disponible), ou la demande de téléchargement. */
export async function ensureWhisperModel(): Promise<ModelId | null> {
  const models = await commands.getAiModels();
  const preference: ModelId[] = [
    "whisper_small",
    "whisper_medium",
    "whisper_large_turbo",
    "whisper_base",
    "whisper_tiny",
  ];
  const installed = preference.find((id) => models.some((m) => m.id === id && m.installed));
  if (installed) return installed;
  return new Promise((resolve) => {
    modelPrompt.set({ models: models.filter((m) => WHISPER_MODELS.includes(m.id)), resolve });
  });
}

/** Attend la fin du téléchargement d'un modèle (événements `ModelDownload`). */
export function waitForDownload(model: ModelId): Promise<boolean> {
  return new Promise((resolve) => {
    const stop = downloadsStore.subscribe(() => {
      const state = downloadsStore.get()[model];
      if (state?.state === "ready" || state?.state === "failed") {
        stop();
        resolve(state.state === "ready");
      }
    });
  });
}

/**
 * Transcrire un média : la fenêtre « Transcrire » fait choisir le modèle (téléchargé si besoin)
 * et la langue (Automatique : Whisper la détecte), puis lance la tâche de fond (`startTranscription`).
 */
export function transcribe(media: string): Promise<void> {
  transcribePrompt.set({ media });
  return Promise.resolve();
}

/**
 * Transcrit sans fenêtre quand Bob a besoin des mots (essai du 2026-12-02 : l'utilisateur
 * devait cliquer puis redemander). Modèle retenu, sinon le plus précis installé ; langue du
 * dernier essai. Aucun modèle installé : la fenêtre s'ouvre (téléchargement à accepter).
 */
export async function transcribeForBob(media: string): Promise<void> {
  const model = await installedModel();
  if (!model) return transcribe(media);
  await startTranscription(media, model, readPreferredLanguage());
}

/** Le modèle retenu s'il est installé, sinon le plus précis installé ; `null` : aucun. */
async function installedModel(): Promise<ModelId | null> {
  const models = await commands.getAiModels().catch(() => [] as ModelInfo[]);
  const installed = (id: ModelId) => models.some((m) => m.id === id && m.installed);
  const saved = preferredModel.get();
  if (saved && installed(saved)) return saved;
  return [...WHISPER_MODELS].reverse().find(installed) ?? null;
}

/** Délai laissé au statut « en cours » pour arriver après la fermeture de la fenêtre. */
const PROMPT_GRACE_MS = 1500;

/**
 * Transcrit `media` comme pour Bob puis ATTEND la fin (dérush : sans les mots, une vidéo parlée
 * n'est qu'un long plan). `false` : échec, arrêt, ou fenêtre « Transcrire » fermée sans lancer.
 */
export async function transcribeAndWait(media: string): Promise<boolean> {
  const before = aiStatusesStore.get()[media];
  const model = await installedModel();
  if (model) {
    try {
      await commands.transcribeMedia(media, model, readPreferredLanguage());
    } catch {
      return false;
    }
  } else {
    void transcribe(media);
  }
  return new Promise((resolve) => {
    let grace: ReturnType<typeof setTimeout> | null = null;
    const stops: (() => void)[] = [];
    const done = (ok: boolean) => {
      for (const stop of stops) stop();
      if (grace) clearTimeout(grace);
      resolve(ok);
    };
    const check = () => {
      const now = aiStatusesStore.get()[media];
      // Un nouveau statut : la transcription est partie (ou finie, ou arrêtée).
      if (now && now !== before) {
        if (grace) clearTimeout(grace);
        grace = null;
        if (now.state === "ready") done(true);
        else if (now.state !== "pending" && now.state !== "running") done(false);
        return;
      }
      if (!model && !transcribePrompt.get() && !grace) {
        grace = setTimeout(() => done(false), PROMPT_GRACE_MS);
      }
    };
    stops.push(aiStatusesStore.subscribe(check), transcribePrompt.subscribe(check));
    check();
  });
}

export async function startTranscription(
  media: string,
  model: ModelId,
  /** `null` = Automatique : le backend reçoit `None` et Whisper détecte la langue. */
  language: string | null,
): Promise<void> {
  try {
    await commands.transcribeMedia(media, model, language);
  } catch (error) {
    notify("error", `${i18n.t("transcript.failed")} ${String(error)}`);
  }
}

export function formatMegabytes(bytes: number, language: string): string {
  return `${new Intl.NumberFormat(language, { maximumFractionDigits: 0 }).format(bytes / 1_000_000)} ${i18n.t("units.mb")}`;
}
