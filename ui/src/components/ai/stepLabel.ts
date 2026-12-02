import i18n, { tk } from "../../i18n";
import { AGENT_NAME } from "./cursor";

/**
 * Ce que Bob fait en ce moment, en une phrase précise (« Bob analyse interview.mp4… »), à la
 * place de « réflexion… » dès qu'un outil démarre (`step_started`). Jamais le nom de l'outil ni
 * ses arguments à l'écran. Calculé dans la fenêtre principale (elle a le projet) et transporté
 * tel quel par la vue vers la fenêtre détachée.
 */

/** Images regardées par `look_media` quand Bob n'en précise pas (même règle que Rust). */
const DEFAULT_FRAMES = 4;

/** Arguments de l'outil, lus sans jamais planter (JSON abîmé : objet vide). */
function parseInput(input: string): Record<string, unknown> {
  try {
    const value: unknown = JSON.parse(input);
    return typeof value === "object" && value !== null ? (value as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

/** Libellé court d'une étape (« lit la transcription »), repli « regarde le projet ». */
export function stepVerb(tool: string): string {
  return i18n.exists(`agentSteps.${tool}`) ? tk(`agentSteps.${tool}`) : tk("agentSteps.other");
}

/**
 * Phrase de l'étape en cours. `mediaName` donne le nom de fichier d'un média du projet
 * (`null` s'il est inconnu : on retombe sur la phrase générique).
 */
export function runningLabel(
  step: { tool: string; input: string },
  mediaName: (id: string) => string | null,
): string {
  const input = parseInput(step.input);
  const agent = AGENT_NAME;
  const name = typeof input.media === "string" ? mediaName(input.media) : null;
  switch (step.tool) {
    case "get_outline":
      if (name) return tk("agentRunning.analyze", { agent, name });
      break;
    case "get_transcript":
      if (name) return tk("agentRunning.readTranscript", { agent, name });
      break;
    case "look_media":
      if (name) {
        const count = Array.isArray(input.frames) ? input.frames.length : DEFAULT_FRAMES;
        return tk("agentRunning.lookMedia", { agent, name, count: count || DEFAULT_FRAMES });
      }
      break;
    case "look_sequence":
      return tk("agentRunning.lookSequence", { agent });
    case "find_media":
      if (typeof input.query === "string" && input.query.trim()) {
        return tk("agentRunning.findMedia", { agent, query: input.query.trim() });
      }
      break;
    case "apply_preset":
      if (input.preset === "layout.reframe") return tk("agentRunning.faces", { agent });
      if (input.preset === "track") return tk("agentRunning.track", { agent });
      break;
  }
  return tk("agentRunning.generic", { agent, step: stepVerb(step.tool) });
}

/** Temps écoulé à montrer : rien avant 3 s, puis « 12 s », « 1 min 05 s ». */
export function elapsedText(ms: number): string | null {
  if (ms < 3000) return null;
  const total = Math.floor(ms / 1000);
  if (total < 60) return tk("agentRunning.seconds", { s: total });
  const s = String(total % 60).padStart(2, "0");
  return tk("agentRunning.minutes", { m: Math.floor(total / 60), s });
}

/**
 * Complément de la ligne de l'étape en cours : l'avancement s'il est connu (« 40 % »), sinon
 * le temps écoulé après 3 s.
 */
export function runningDetail(progress: number | null, elapsedMs: number): string | null {
  if (progress !== null) {
    const n = Math.round(Math.min(1, Math.max(0, progress)) * 100);
    return tk("agentRunning.percent", { n });
  }
  return elapsedText(elapsedMs);
}
