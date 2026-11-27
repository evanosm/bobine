import type { MonthlyUsage_Serialize as Usage } from "../../bindings";
import { creditsLeftOf, creditsStage } from "./credits";

/**
 * Messages de conversion (V8) : solde de crédits bas ou à zéro, essai Pro. Le récapitulatif du
 * mois et le conseil après une absence sont retirés (0.4.3). Ici, uniquement des fonctions pures :
 * l'état déjà montré est passé en entrée et ressort en sortie, `sync.ts` le garde et affiche les
 * messages.
 */

const DAY_MS = 86_400_000;

/** Ce que l'utilisateur a déjà vu ; chaque champ est absent tant que rien n'a été montré. */
export type Seen = {
  /** `period_start` pour lequel l'alerte de solde bas / à zéro a été montrée. */
  creditsLow?: string;
  creditsZero?: string;
  /** Essai vu : début, et fin tant qu'on n'a pas annoncé qu'il est fini. */
  trialStartedAt?: string;
  trialEndsAt?: string | null;
};

export type ConversionNotice =
  | { kind: "creditsLow"; left: number }
  | { kind: "creditsZero" }
  | { kind: "trialStart" }
  | { kind: "trialEnd" };

/** Jours entiers restants d'un essai (au moins 1 tant qu'il court). */
export function trialDaysLeft(endsAt: string, now: number): number {
  const end = Date.parse(endsAt);
  if (Number.isNaN(end)) return 0;
  return Math.max(1, Math.ceil((end - now) / DAY_MS));
}

/**
 * Messages à montrer maintenant pour ces compteurs, et ce qu'il faut retenir. Chaque message est
 * montré une seule fois (par période pour le solde, par essai pour l'essai).
 */
export function conversionNotices(
  usage: Usage,
  seen: Seen,
  now: number,
): { notices: ConversionNotice[]; seen: Seen } {
  const notices: ConversionNotice[] = [];
  const next: Seen = { ...seen };
  const period = usage.period_start ?? "none";

  if (usage.trial && seen.trialStartedAt !== usage.trial.started_at) {
    notices.push({ kind: "trialStart" });
    next.trialStartedAt = usage.trial.started_at;
    next.trialEndsAt = usage.trial.ends_at;
  } else if (usage.trial) {
    next.trialEndsAt = usage.trial.ends_at;
  } else if (seen.trialEndsAt) {
    const ended = Date.parse(seen.trialEndsAt) <= now;
    // Un essai converti en abonnement n'a pas besoin qu'on lui montre les offres.
    if (ended && usage.subscription_status !== "active") notices.push({ kind: "trialEnd" });
    if (ended) next.trialEndsAt = null;
  }

  const stage = creditsStage(usage);
  if (stage === "creditsZero" && seen.creditsZero !== period) {
    notices.push({ kind: "creditsZero" });
    next.creditsZero = period;
  } else if (stage === "creditsLow" && seen.creditsLow !== period) {
    notices.push({ kind: "creditsLow", left: creditsLeftOf(usage) ?? 0 });
    next.creditsLow = period;
  }
  return { notices, seen: next };
}

const STORAGE_KEY = "bobine.conversion";

export function loadSeen(): Seen {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    const parsed: unknown = raw ? JSON.parse(raw) : {};
    return typeof parsed === "object" && parsed !== null ? (parsed as Seen) : {};
  } catch {
    return {};
  }
}

export function saveSeen(seen: Seen): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(seen));
  } catch {
    // Stockage indisponible : le message pourra revenir, sans gravité.
  }
}
