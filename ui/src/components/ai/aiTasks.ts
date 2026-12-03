import type { AiTaskFailure } from "../../bindings";
import i18n, { tk } from "../../i18n";
import { usageStore } from "../account/account";
import { DEFAULT_FACTOR_MILLI } from "./estimate";

/**
 * Tâches de fond de l'IA (dérush, habillage de la sélection ; `crates/app/src/ai_jobs.rs`) :
 * traduction des échecs et coefficient de crédits du serveur.
 */

export function isTaskFailure(error: unknown): error is AiTaskFailure {
  return (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    "detail" in error &&
    typeof (error as { code: unknown }).code === "string"
  );
}

/**
 * Phrase à montrer pour un échec. `effect_outdated` (et `failed` d'un effet) ont un détail déjà
 * dans la langue de l'interface, écrit par Rust : affiché tel quel. Les autres codes sont traduits.
 */
export function taskFailureText(error: unknown, kind: "derush" | "effect"): string {
  if (!isTaskFailure(error)) return i18n.t("aiTasks.errors.failed");
  if (error.code === "effect_outdated" && error.detail) return error.detail;
  if (error.code === "failed" && kind === "effect" && error.detail) return error.detail;
  return tk(`aiTasks.errors.${error.code}`);
}

/** Coefficient du serveur pour les estimations en crédits (1,00 tant qu'il n'a pas répondu). */
export function creditsFactor(): number {
  const usage = usageStore.get();
  return (
    (usage.state === "ready" ? usage.usage.credits?.factor_milli : undefined) ??
    DEFAULT_FACTOR_MILLI
  );
}
