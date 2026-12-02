import { afterEach, describe, expect, it, vi } from "vitest";
import type { AccountView_Serialize as AccountView } from "../../bindings";
import { tk } from "../../i18n";
import { describeFailure } from "../ai/conversation";
import {
  accountErrorText,
  cleanCode,
  firstNameOf,
  greetingOf,
  guessFirstName,
  initialOf,
  isCompleteCode,
  rememberForSplash,
  SPLASH_ACCOUNT_KEY,
  usedShare,
  videoAllowed,
} from "./account";

describe("compteurs du compte", () => {
  it("caps the used share at 100 % and counts a zero limit as fully used", () => {
    expect(usedShare({ used: 50, limit: 200 })).toBe(0.25);
    expect(usedShare({ used: 300, limit: 200 })).toBe(1);
    expect(usedShare({ used: 0, limit: 0 })).toBe(1);
  });

  it("translates an account failure by its code and falls back to the server message", () => {
    expect(accountErrorText({ code: "refused", detail: "x" })).toBe(tk("account.errors.refused"));
    expect(accountErrorText("n'importe quoi")).toBe(tk("account.errors.server"));
  });
});

describe("connexion par code e-mail", () => {
  it("keeps only the digits of a pasted code, ten at most", () => {
    expect(cleanCode(" 123 456 ")).toBe("123456");
    expect(cleanCode("12-34-56-78")).toBe("12345678");
    expect(cleanCode("12345678901234")).toBe("1234567890");
  });

  it("accepts six to ten digits because the project decides the code length", () => {
    expect(isCompleteCode("12345")).toBe(false);
    expect(isCompleteCode("123456")).toBe(true);
    expect(isCompleteCode("12345678")).toBe(true);
    expect(isCompleteCode("12345678901")).toBe(false);
  });

  it("draws the avatar from the first letter of the name or the address", () => {
    expect(initialOf("ana@exemple.fr")).toBe("A");
    expect(initialOf(null)).toBe("?");
  });
});

describe("plus de crédits pour Bob", () => {
  it("flags a 402 so the message offers to buy credits, without a retry", () => {
    const failure = describeFailure({ code: "credits_exhausted", detail: "402" });
    expect(failure.exhausted).toBe(true);
    expect(failure.retryable).toBe(false);
    expect(failure.text).toBe(tk("agent.errors.credits_exhausted"));
  });

  it("does not flag other failures as exhausted credits", () => {
    expect(describeFailure({ code: "network", detail: "x" }).exhausted).toBe(false);
  });
});

describe("prénom et salutation", () => {
  afterEach(() => vi.unstubAllGlobals());
  const signedIn = (over: Partial<AccountView>): AccountView => ({
    configured: true,
    signed_in: true,
    email: "evan.osmont@exemple.fr",
    first_name: null,
    access: { status: "free", reason: "no_account" },
    pricing_available: true,
    mcp_allowed: false,
    ...over,
  });

  it("devine le prénom dans l'adresse seulement quand elle en a l'air", () => {
    expect(guessFirstName("evan.martin@exemple.fr")).toBe("Evan");
    expect(guessFirstName("LEA-martin@exemple.fr")).toBe("Lea");
    expect(guessFirstName("élodie@exemple.fr")).toBe("Élodie");
    expect(guessFirstName("contact42@exemple.fr")).toBeNull();
    expect(guessFirstName("j.dupont@exemple.fr")).toBeNull();
    expect(guessFirstName(null)).toBeNull();
  });

  it("préfère le prénom donné à celui de l'adresse, et rien sans connexion", () => {
    expect(firstNameOf(signedIn({ first_name: "Ev" }))).toBe("Ev");
    expect(firstNameOf(signedIn({}))).toBe("Evan");
    expect(firstNameOf(signedIn({ signed_in: false }))).toBeNull();
    expect(firstNameOf(null)).toBeNull();
  });

  it("dit bonjour le jour et bonsoir le soir, avec ou sans prénom", () => {
    expect(greetingOf("Evan", new Date(2026, 10, 20, 9))).toBe(
      tk("greeting.dayName", { name: "Evan" }),
    );
    expect(greetingOf("Evan", new Date(2026, 10, 20, 21))).toBe(
      tk("greeting.eveningName", { name: "Evan" }),
    );
    expect(greetingOf(null, new Date(2026, 10, 20, 9))).toBe(tk("greeting.day"));
  });

  it("garde le rappel du splash connecté et l'efface à la déconnexion", () => {
    const data = new Map<string, string>();
    vi.stubGlobal("localStorage", {
      getItem: (key: string) => data.get(key) ?? null,
      setItem: (key: string, value: string) => data.set(key, value),
      removeItem: (key: string) => data.delete(key),
    });
    rememberForSplash(signedIn({ first_name: "Evan" }));
    const saved = JSON.parse(localStorage.getItem(SPLASH_ACCOUNT_KEY) ?? "null");
    expect(saved).toMatchObject({ name: "Evan", lead: tk("splash.welcome"), plan: null });
    rememberForSplash(signedIn({ signed_in: false }));
    expect(localStorage.getItem(SPLASH_ACCOUNT_KEY)).toBeNull();
  });

  it("ne laisse Bob regarder les rushes qu'avec l'accord vidéo du jeton d'un compte connecté", () => {
    const claims = {
      sub: "u",
      plan: "pro" as const,
      seats: 1,
      quota: { requests: 0, edit_hours: 0, storage_gb: 0 },
      credits: 1500,
      period_end: 0,
      mcp: false,
      brand_kits: 0,
      iat: 0,
      exp: 0,
    };
    const agreed = signedIn({ access: { status: "active", claims: { ...claims, video: true } } });
    expect(videoAllowed(agreed)).toBe(true);
    expect(
      videoAllowed(signedIn({ access: { status: "active", claims: { ...claims, video: false } } })),
    ).toBe(false);
    expect(videoAllowed({ ...agreed, signed_in: false })).toBe(false);
    expect(videoAllowed(signedIn({}))).toBe(false);
    expect(videoAllowed(null)).toBe(false);
  });
});
