import type {
  AccountView_Serialize as AccountView,
  MonthlyUsage_Serialize as Usage,
} from "../../bindings";
import { accountStore, usageStore } from "../account/account";

/**
 * Comment l'agent intégré peut répondre (V8). Plus de BYOK (2026-11-20) : tout passe par le compte.
 * - `credits` : compte connecté, demandes décomptées par le proxy Bobine ;
 * - `signIn` : build avec comptes, pas encore connecté (15 demandes offertes par mois) ;
 * - `none` : build sans services de compte, l'agent n'existe pas ;
 * - `null` : compte pas encore lu.
 */
export type AgentAccess = "credits" | "signIn" | "none";

export function agentAccessOf(account: AccountView | null): AgentAccess | null {
  if (!account) return null;
  if (!account.configured) return "none";
  return account.signed_in ? "credits" : "signIn";
}

export function agentAccess(): AgentAccess | null {
  return agentAccessOf(accountStore.get());
}

/** Demandes encore possibles : reste du quota du mois plus les packs. */
export function requestsLeft(usage: Usage): number {
  const month = Math.max(0, usage.requests.limit - usage.requests.used);
  return month + usage.packs.reduce((sum, pack) => sum + pack.requests_left, 0);
}

/** Demandes restantes connues (compteurs lus), sinon `null`. */
export function creditsLeft(): number | null {
  const usage = usageStore.get();
  return usage.state === "ready" ? requestsLeft(usage.usage) : null;
}

/** Les packs sont réservés aux offres payantes (knowledge/13 §2). */
export function canBuyPack(): boolean {
  const access = accountStore.get()?.access;
  return access !== undefined && access.status !== "free" && access.claims.plan !== "free";
}

/** Le site propose la remise de retour (−30 % sur la première échéance) à ce compte. */
export function winbackOffered(): boolean {
  const usage = usageStore.get();
  return usage.state === "ready" && usage.usage.offers.winback;
}
