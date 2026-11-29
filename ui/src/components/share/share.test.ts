import { describe, expect, it } from "vitest";
import type {
  AccountView_Serialize as AccountView,
  Claims_Serialize as Claims,
} from "../../bindings";
import { tk } from "../../i18n";
import { isShareable } from "../export/exportStore";
import { defaultExpiry, LINK_DAYS, shareErrorText, shareGate } from "./share";

function account(over: Partial<AccountView>): AccountView {
  return {
    configured: true,
    signed_in: true,
    email: "evan@exemple.fr",
    first_name: null,
    access: { status: "free", reason: "no_account" },
    pricing_available: true,
    mcp_allowed: false,
    ...over,
  };
}

describe("partager un export", () => {
  it("demande un compte connecté puis une offre payante", () => {
    expect(shareGate(null)).toBe("unconfigured");
    expect(shareGate(account({ configured: false }))).toBe("unconfigured");
    expect(shareGate(account({ signed_in: false }))).toBe("signed_out");
    expect(shareGate(account({}))).toBe("free");
    const claims = { plan: "starter" } as unknown as Claims;
    expect(shareGate(account({ access: { status: "active", claims } }))).toBe("ok");
  });

  it("ne propose Partager que pour une vidéo, pas pour un son seul", () => {
    expect(isShareable("/exports/Montage.MP4")).toBe(true);
    expect(isShareable("C:\\exports\\clip.mov")).toBe(true);
    expect(isShareable("/exports/voix.wav")).toBe(false);
  });

  it("crée le lien pour 30 jours", () => {
    const now = new Date("2026-11-29T10:00:00.000Z");
    expect(LINK_DAYS).toBe(30);
    expect(defaultExpiry(now)).toBe("2026-12-29T10:00:00.000Z");
  });
});

describe("refus expliqués", () => {
  it("dit l'espace utilisé et la limite quand le stockage est plein", () => {
    const text = shareErrorText(
      { code: "quota", used: 9_800_000_000, limit: 10_000_000_000, detail: "" },
      "fr",
    );
    expect(text).toBe(tk("share.errors.quotaOf", { used: "9,8 Go", limit: "10 Go" }));
  });

  it("cite la taille permise d'un fichier trop gros, sinon une phrase générale", () => {
    expect(
      shareErrorText({ code: "too_large", used: null, limit: 20_000_000_000, detail: "" }, "fr"),
    ).toBe(tk("share.errors.tooLargeOf", { limit: "20 Go" }));
    expect(shareErrorText({ code: "too_large", used: null, limit: null, detail: "" })).toBe(
      tk("share.errors.too_large"),
    );
    expect(shareErrorText({ code: "plan", used: null, limit: null, detail: "" })).toBe(
      tk("share.errors.plan"),
    );
    expect(shareErrorText(new Error("x"))).toBe(tk("share.errors.server"));
  });
});
