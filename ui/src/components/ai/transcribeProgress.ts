import type { TranscribeStage } from "../../bindings";

/** Clé de libellé de chaque étape (`transcribeStatus.stage.*`), en mots simples. */
type StageKey = `transcribeStatus.stage.${TranscribeStage | "waiting"}`;
export function stageKey(stage: TranscribeStage | null | undefined): StageKey {
  return `transcribeStatus.stage.${stage ?? "waiting"}`;
}

/** Avancement avant lequel l'estimation du temps restant n'est pas fiable. */
const MIN_PROGRESS = 0.03;
/** Durée de transcription avant laquelle on ne donne pas d'estimation (secondes). */
const MIN_SECONDS = 5;
/** Part de la nouvelle mesure reprise dans la vitesse lissée (le reste vient de l'ancienne). */
const SMOOTHING = 0.2;

/** Ce qu'on retient de la transcription en cours pour estimer le temps restant. */
export type Estimate = {
  stage: TranscribeStage | null;
  /** Instant (ms) où l'étape « transcription » a commencé. */
  startedAt: number;
  /** Secondes pour avancer de 0 à 1, lissées ; `null` tant que ce n'est pas fiable. */
  secondsPerUnit: number | null;
};

/**
 * Met à jour l'estimation avec un nouvel avancement reçu de Rust. Seule l'étape « transcription »
 * est chronométrée (les autres sont brèves et sans avancement). La vitesse est la moyenne depuis
 * le début de l'étape, puis lissée : le temps restant ne saute pas et ne revient pas en arrière.
 */
export function nextEstimate(
  previous: Estimate | null,
  stage: TranscribeStage | null,
  progress: number,
  now: number,
): Estimate {
  if (stage !== "transcribing" || previous?.stage !== "transcribing") {
    return { stage, startedAt: now, secondsPerUnit: null };
  }
  const seconds = (now - previous.startedAt) / 1000;
  if (progress < MIN_PROGRESS || seconds < MIN_SECONDS) return previous;
  const measured = seconds / progress;
  const smoothed =
    previous.secondsPerUnit === null
      ? measured
      : previous.secondsPerUnit + SMOOTHING * (measured - previous.secondsPerUnit);
  return { ...previous, secondsPerUnit: smoothed };
}

/** Secondes restantes à l'avancement affiché, ou `null` quand l'estimation n'est pas fiable. */
export function remainingSeconds(estimate: Estimate | null, progress: number): number | null {
  if (estimate?.stage !== "transcribing" || estimate.secondsPerUnit === null) return null;
  return Math.max(0, (1 - progress) * estimate.secondsPerUnit);
}

/** Libellé du temps restant : clé i18n et nombre (« environ 2 min »). Arrondi vers le haut. */
type RemainingKey =
  | "transcribeStatus.remainingSoon"
  | "transcribeStatus.remainingSeconds"
  | "transcribeStatus.remainingMinutes";
export function remainingLabel(seconds: number): { key: RemainingKey; count: number } {
  if (seconds < 10) return { key: "transcribeStatus.remainingSoon", count: 0 };
  if (seconds < 90)
    return { key: "transcribeStatus.remainingSeconds", count: Math.ceil(seconds / 10) * 10 };
  return { key: "transcribeStatus.remainingMinutes", count: Math.ceil(seconds / 60) };
}

/**
 * Avancement affiché : rejoint la valeur reçue en douceur (constante de temps 250 ms, un peu
 * plus que l'intervalle entre deux envois) et ne recule jamais, pour que la barre n'ait ni saut
 * ni retour. `dtMs` : temps écoulé depuis l'image précédente.
 */
export function approach(displayed: number, target: number, dtMs: number): number {
  if (target <= displayed) return displayed;
  const next = displayed + (target - displayed) * (1 - Math.exp(-dtMs / 250));
  return Math.min(target, next);
}
