import { describe, expect, it } from "vitest";
import type {
  AccountView_Serialize as AccountView,
  MonthlyUsage_Serialize as Usage,
} from "../../bindings";
import { agentAccessOf, requestsLeft } from "./agentAccess";

function account(over: Partial<AccountView>): AccountView {
  return {
    configured: true,
    signed_in: false,
    email: null,
    first_name: null,
    access: { status: "free", reason: "no_account" },
    pricing_available: true,
    ...over,
  };
}

describe("accès à l'agent", () => {
  it("un compte connecté passe par les crédits, même en développement (plus de BYOK)", () => {
    expect(agentAccessOf(account({ signed_in: true }))).toBe("credits");
  });

  it("sans connexion, l'agent propose de se connecter au lieu de bloquer", () => {
    expect(agentAccessOf(account({}))).toBe("signIn");
  });

  it("un build sans services de compte n'a pas d'agent", () => {
    expect(agentAccessOf(account({ configured: false }))).toBe("none");
  });

  it("reste inconnu tant que le compte n'est pas lu", () => {
    expect(agentAccessOf(null)).toBeNull();
  });
});

describe("demandes restantes", () => {
  const usage = (used: number, limit: number, packs: number[]): Usage => ({
    plan: "starter",
    seats: 1,
    period_start: null,
    period_end: null,
    requests: { used, limit },
    edit_seconds: { used: 0, limit: 0 },
    packs: packs.map((left, i) => ({
      id: `p${i}`,
      requests_left: left,
      edit_seconds_left: 0,
      expires_at: null,
    })),
    subscription_status: null,
    trial: null,
    offers: { winback: false, annual_switch: false, pause: false },
    previous: null,
  });

  it("additionne le reste du mois et les packs", () => {
    expect(requestsLeft(usage(50, 60, [50, 12]))).toBe(72);
  });

  it("un mois dépassé ne retire rien aux packs", () => {
    expect(requestsLeft(usage(70, 60, [8]))).toBe(8);
  });
});
