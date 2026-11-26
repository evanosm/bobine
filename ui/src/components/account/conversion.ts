import type { MonthlyUsage_Serialize as Usage } from "../../bindings";
import { requestsLeft } from "../ai/agentAccess";

/**
 * Messages de conversion et de rétention (V8) : avertissements de quota, essai Pro, récapitulatif
 * du mois, conseil après une longue absence. Ici, uniquement des fonctions pures : l'état déjà
 * montré est passé en entrée et ressort en sortie, `sync.ts` le garde et affiche les messages.
 */

/** Part du quota du mois à partir de laquelle on prévient. */
export const WARN_SHARE = 0.8;
/** Jours sans demande à l'agent avant le conseil, et délai minimal entre deux conseils. */
export const IDLE_DAYS = 14;
export const TIP_EVERY_DAYS = 30;
const DAY_MS = 86_400_000;

/** Ce que l'utilisateur a déjà vu ; chaque champ est absent tant que rien n'a été montré. */
export type Seen = {
  /** `period_start` pour lequel l'avertissement à 80 % / à 0 a été montré. */
  quota80?: string;
  quota0?: string;
  /** Dernière période vue (récapitulatif du mois dernier). */
  period?: string;
  /** Essai vu : début, et fin tant qu'on n'a pas annoncé qu'il est fini. */
  trialStartedAt?: string;
  trialEndsAt?: string | null;
  /** Heure (ms) de la dernière demande à l'agent, du dernier conseil montré. */
  lastRequestAt?: number;
  tipAt?: number;
};

export type ConversionNotice =
  | { kind: "quota80"; left: number }
  | { kind: "quota0" }
  | { kind: "trialStart" }
  | { kind: "trialEnd" }
  | { kind: "recap"; requests: number; edit_seconds: number };

/** Un pack couvre-t-il la suite ? Alors le quota du mois seul ne dit rien d'inquiétant. */
function packRequests(usage: Usage): number {
  return usage.packs.reduce((sum, pack) => sum + pack.requests_left, 0);
}

/** Avertissement de quota dû : « il reste N demandes » à 80 %, « plus rien » à 0. */
export function quotaStage(usage: Usage): "quota80" | "quota0" | null {
  const { used, limit } = usage.requests;
  if (limit <= 0) return null;
  if (requestsLeft(usage) <= 0) return "quota0";
  if (packRequests(usage) === 0 && used / limit >= WARN_SHARE) return "quota80";
  return null;
}

/** Jours entiers restants d'un essai (au moins 1 tant qu'il court). */
export function trialDaysLeft(endsAt: string, now: number): number {
  const end = Date.parse(endsAt);
  if (Number.isNaN(end)) return 0;
  return Math.max(1, Math.ceil((end - now) / DAY_MS));
}

/**
 * Messages à montrer maintenant pour ces compteurs, et ce qu'il faut retenir. Chaque message est
 * montré une seule fois (par période pour le quota, par essai pour l'essai).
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

  if (
    seen.period !== undefined &&
    seen.period !== period &&
    usage.previous &&
    usage.previous.requests > 0
  ) {
    notices.push({
      kind: "recap",
      requests: usage.previous.requests,
      edit_seconds: usage.previous.edit_seconds,
    });
  }
  next.period = period;

  const stage = quotaStage(usage);
  if (stage === "quota0" && seen.quota0 !== period) {
    notices.push({ kind: "quota0" });
    next.quota0 = period;
  } else if (stage === "quota80" && seen.quota80 !== period) {
    notices.push({ kind: "quota80", left: requestsLeft(usage) });
    next.quota80 = period;
  }
  return { notices, seen: next };
}

/** Conseil après une longue absence : offre payante (ou essai), déjà utilisé, au plus un par mois. */
export function shouldShowIdleTip(usage: Usage, seen: Seen, now: number): boolean {
  if (usage.plan === "free" || seen.lastRequestAt === undefined) return false;
  if (now - seen.lastRequestAt < IDLE_DAYS * DAY_MS) return false;
  return seen.tipAt === undefined || now - seen.tipAt >= TIP_EVERY_DAYS * DAY_MS;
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
