import { describe, expect, it } from "vitest";
import { highlightParts } from "./highlight";

describe("highlightParts", () => {
  it("surligne chaque occurrence de la requête, sans tenir compte de la casse", () => {
    expect(highlightParts("Bonjour à tous, bonjour", "bonjour")).toEqual([
      { text: "Bonjour", match: true },
      { text: " à tous, ", match: false },
      { text: "bonjour", match: true },
    ]);
  });

  it("un extrait sans la requête reste entier", () => {
    expect(highlightParts("rien ici", "chat")).toEqual([{ text: "rien ici", match: false }]);
    expect(highlightParts("rien ici", "  ")).toEqual([{ text: "rien ici", match: false }]);
  });
});
