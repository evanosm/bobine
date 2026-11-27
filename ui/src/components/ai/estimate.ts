import { type AgentAsk_Deserialize as AgentAsk, commands } from "../../bindings";
import { createStore } from "../../lib/store";
import { calibrated, loadCalibration, saveCalibration, withDemand } from "../account/credits";

/**
 * Estimation en crédits de la demande en cours de saisie (docs/compte/credits.md §3) : calculée
 * par Rust sans réseau (`estimate_agent_credits`, barème du serveur), puis recalée sur les
 * dernières demandes réelles de l'utilisateur. `raw` : celle du barème, `value` : celle affichée.
 */
export const estimateStore = createStore<{ raw: number | null; value: number | null }>({
  raw: null,
  value: null,
});

/** Coefficient du serveur au lancement (1,00), tant que `/v1/me/usage` n'a pas répondu. */
export const DEFAULT_FACTOR_MILLI = 1000;

export function clearEstimate(): void {
  if (estimateStore.get().raw !== null) estimateStore.set({ raw: null, value: null });
}

let asked = 0;

export async function estimateAsk(ask: AgentAsk, factorMilli: number): Promise<void> {
  const mine = ++asked;
  const raw = await commands.estimateAgentCredits(ask, factorMilli).catch(() => null);
  // Une frappe plus récente a déjà relancé l'estimation : celle-ci est périmée.
  if (mine !== asked) return;
  estimateStore.set({
    raw,
    value: raw === null ? null : calibrated(raw, loadCalibration()),
  });
}

/** Une demande terminée : son coût réel recale les estimations suivantes. */
export function recordDemand(estimated: number | null, charged: number | null): void {
  if (estimated === null || charged === null) return;
  saveCalibration(withDemand(loadCalibration(), estimated, charged));
}
