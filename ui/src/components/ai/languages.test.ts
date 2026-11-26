import { describe, expect, it } from "vitest";
import { languageChoices, languageName } from "./languages";

describe("langues de transcription", () => {
  it("nomme une langue dans la langue de l'interface, avec une majuscule", () => {
    expect(languageName("fr", "fr")).toBe("Français");
    expect(languageName("fr", "en")).toBe("French");
  });

  it("propose les langues détectées d'abord, sans doublon", () => {
    const choices = languageChoices(["it", "fr"]);
    expect(choices.slice(0, 3)).toEqual(["it", "fr", "en"]);
    expect(choices.filter((c) => c === "fr")).toHaveLength(1);
  });
});
