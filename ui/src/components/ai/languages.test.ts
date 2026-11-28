import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  languageName,
  readPreferredLanguage,
  savePreferredLanguage,
  searchLanguages,
  WHISPER_LANGUAGES,
} from "./languages";

describe("langues de transcription", () => {
  it("nomme une langue dans la langue de l'interface, avec une majuscule", () => {
    expect(languageName("fr", "fr")).toBe("Français");
    expect(languageName("fr", "en")).toBe("French");
  });

  it("propose toutes les langues sans doublon quand la recherche est vide", () => {
    expect(searchLanguages("")).toEqual(WHISPER_LANGUAGES);
    expect(new Set(WHISPER_LANGUAGES).size).toBe(WHISPER_LANGUAGES.length);
  });

  it("trouve le français en tapant le code, le début du nom ou son nom anglais", () => {
    expect(searchLanguages("fr")[0]).toBe("fr");
    expect(searchLanguages("fran")[0]).toBe("fr");
    expect(searchLanguages("French")[0]).toBe("fr");
  });

  it("ignore la casse et les accents dans la recherche", () => {
    expect(searchLanguages("FRANCAIS")).toEqual(["fr"]);
    expect(searchLanguages("allemand")).toEqual(["de"]);
    expect(searchLanguages("Néerlandais")).toEqual(["nl"]);
  });

  it("ne renvoie rien pour une recherche sans correspondance", () => {
    expect(searchLanguages("zzzz")).toEqual([]);
  });
});

describe("dernière langue choisie", () => {
  beforeEach(() => {
    const saved = new Map<string, string>();
    vi.stubGlobal("localStorage", {
      getItem: (key: string) => saved.get(key) ?? null,
      setItem: (key: string, value: string) => void saved.set(key, value),
      removeItem: (key: string) => void saved.delete(key),
    });
  });

  it("vaut Automatique tant que rien n'a été choisi", () => {
    expect(readPreferredLanguage()).toBeNull();
  });

  it("retient la dernière langue choisie", () => {
    savePreferredLanguage("de");
    expect(readPreferredLanguage()).toBe("de");
  });

  it("revient à Automatique quand on choisit Automatique", () => {
    savePreferredLanguage("de");
    savePreferredLanguage(null);
    expect(readPreferredLanguage()).toBeNull();
  });

  it("ignore un code enregistré qui n'est plus pris en charge", () => {
    localStorage.setItem("bobine.transcription.language", "xx");
    expect(readPreferredLanguage()).toBeNull();
  });
});
