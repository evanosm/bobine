import i18n from "../i18n";
import { translateCommandError } from "../project/dispatch";
import { notify } from "./notifications";

/** Une même erreur n'est annoncée qu'une fois par fenêtre de temps (rafales d'un appel en boucle). */
const REPEAT_WINDOW_MS = 30_000;
const recent = new Map<string, number>();

/** Message stable d'une erreur, pour reconnaître une répétition. */
function signature(error: unknown): string {
  if (error instanceof Error) return `${error.name}: ${error.message}`;
  if (typeof error === "object" && error !== null) {
    try {
      return JSON.stringify(error);
    } catch {
      return "objet";
    }
  }
  return String(error);
}

/**
 * Journalise une erreur et la signale une seule fois à l'utilisateur. Point d'entrée commun des
 * appels IPC sans résultat attendu, de l'`ErrorBoundary` et des événements `error` /
 * `unhandledrejection`.
 */
export function reportError(error: unknown, origin = "ui"): void {
  console.error(`[${origin}]`, error);
  const key = signature(error);
  const now = Date.now();
  const last = recent.get(key);
  if (last !== undefined && now - last < REPEAT_WINDOW_MS) return;
  recent.set(key, now);
  const detail = error instanceof Error ? error.message : translateCommandError(error);
  notify("error", `${i18n.t("errors.unexpected")} ${detail}`);
}

/** `.catch(reportIpcError)` : l'appel échoue, l'erreur est journalisée et annoncée. */
export function reportIpcError(error: unknown): void {
  reportError(error, "ipc");
}

let configWarned = false;

/**
 * Écriture de réglages ou de données de confort refusée (disque plein, dossier protégé) : le
 * travail continue, mais l'utilisateur le sait, une seule fois par session.
 */
export function warnConfigNotSaved(error: unknown): void {
  console.error("[config]", error);
  if (configWarned) return;
  configWarned = true;
  notify("error", i18n.t("errors.configNotSaved"));
}

/** Pour les tests : oublie les erreurs déjà annoncées. */
export function resetReportedErrors(): void {
  recent.clear();
}

/** Écoute les erreurs que personne n'a attrapées (promesse rejetée, exception hors rendu). */
export function installGlobalErrorHandlers(): void {
  window.addEventListener("unhandledrejection", (event) => reportError(event.reason, "promesse"));
  window.addEventListener("error", (event) => reportError(event.error ?? event.message, "fenêtre"));
}
