import { describe, expect, it } from "vitest";
import type { AccountView_Serialize as AccountView } from "../../bindings";
import { agentAccessOf } from "./agentAccess";

function account(over: Partial<AccountView>): AccountView {
  return {
    configured: true,
    signed_in: false,
    email: null,
    first_name: null,
    access: { status: "free", reason: "no_account" },
    pricing_available: true,
    mcp_allowed: false,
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
