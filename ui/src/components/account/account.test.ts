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
  hoursOf,
  initialOf,
  isCompleteCode,
  rememberForSplash,
  SPLASH_ACCOUNT_KEY,
  usedShare,
} from "./account";

describe("compteurs du compte", () => {
  it("shows rush hours with one decimal, never seconds", () => {
    expect(hoursOf(7200)).toBe(2);
    expect(hoursOf(5400)).toBe(1.5);
    expect(hoursOf(0)).toBe(0);
  });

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

describe("quota vide de l'agent", () => {
  it("flags a quota failure so the message offers a pack, without a retry", () => {
    const failure = describeFailure({ code: "quota_exceeded", detail: "402" });
    expect(failure.quota).toBe(true);
    expect(failure.retryable).toBe(false);
    expect(failure.text).toContain("pack");
  });

  it("does not flag other failures as quota", () => {
    expect(describeFailure({ code: "network", detail: "x" }).quota).toBe(false);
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
});
