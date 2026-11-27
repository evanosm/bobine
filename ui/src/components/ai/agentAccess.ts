import type { AccountView_Serialize as AccountView } from "../../bindings";
import { accountStore, usageStore } from "../account/account";
import { creditsLeftOf } from "../account/credits";

/**
 * Comment l'agent intégré peut répondre (V8). Plus de BYOK (2026-11-20) : tout passe par le compte.
 * - `credits` : compte connecté, demandes décomptées en crédits par le proxy Bobine ;
 * - `signIn` : build avec comptes, pas encore connecté (15 crédits offerts par mois) ;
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

/** Solde de crédits connu (mois et packs), sinon `null`. */
export function creditsLeft(): number | null {
  const usage = usageStore.get();
  return usage.state === "ready" ? creditsLeftOf(usage.usage) : null;
}
