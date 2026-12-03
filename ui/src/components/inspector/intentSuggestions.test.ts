import { describe, expect, it } from "vitest";
import type { AppliedRow } from "./appliedRows";
import { type IntentContext, intentSuggestions } from "./intentSuggestions";

const base: IntentContext = {
  subject: "video",
  hasAudio: true,
  voiceCleaned: false,
  multiple: false,
  rows: [],
};
const row = (fields: Partial<AppliedRow>): AppliedRow =>
  ({ id: "r", clips: ["c"], pending: false, ...fields }) as AppliedRow;

describe("suggestions de « Que veux-tu changer ? »", () => {
  it("une vidéo : seulement des habillages que Bob sait faire", () => {
    expect(intentSuggestions(base)).toEqual(["slowZoom", "impactZoom", "hookTitle", "nameTag"]);
  });

  it("jamais plus de quatre suggestions", () => {
    expect(intentSuggestions(base).length).toBeLessThanOrEqual(4);
  });

  it("une vidéo déjà zoomée ne propose plus de zoom lent", () => {
    const rows = [row({ kind: "motion", prop: "scale", points: 2 })];
    expect(intentSuggestions({ ...base, rows })).not.toContain("slowZoom");
  });

  it("un son, un texte, une forme ou un pivot : aucune suggestion (Bob ne les retouche plus)", () => {
    for (const subject of ["audio", "text", "shape", "other"] as const) {
      expect(intentSuggestions({ ...base, subject })).toEqual([]);
    }
  });

  it("plusieurs clips : un titre d'accroche", () => {
    expect(intentSuggestions({ ...base, multiple: true })).toEqual(["hookTitle"]);
  });
});
