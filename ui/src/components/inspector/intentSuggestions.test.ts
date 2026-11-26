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
  it("une vidéo parlée : nettoyer la voix, zoom lent", () => {
    expect(intentSuggestions(base)).toEqual(["cleanVoice", "slowZoom"]);
  });

  it("jamais plus de quatre suggestions", () => {
    expect(intentSuggestions({ ...base, hasAudio: false }).length).toBeLessThanOrEqual(4);
  });

  it("une vidéo déjà zoomée propose d'enlever le zoom", () => {
    const rows = [row({ kind: "motion", prop: "scale", points: 2 })];
    expect(intentSuggestions({ ...base, rows })).toContain("removeZoom");
    expect(intentSuggestions({ ...base, rows })).not.toContain("slowZoom");
  });

  it("ne propose pas de nettoyer une voix déjà nettoyée", () => {
    expect(intentSuggestions({ ...base, voiceCleaned: true })).not.toContain("cleanVoice");
  });

  it("un son, un texte ont leurs propres suggestions", () => {
    expect(intentSuggestions({ ...base, subject: "audio" })).toEqual([
      "cleanVoice",
      "louder",
      "fadeInOut",
    ]);
    expect(intentSuggestions({ ...base, subject: "text" })).toEqual([
      "entrance",
      "readable",
      "lowerThird",
    ]);
  });

  it("plusieurs clips : un fondu d'entrée et de sortie, sauf s'il y en a déjà", () => {
    expect(intentSuggestions({ ...base, multiple: true })).toEqual(["fadeInOut"]);
    const rows = [row({ kind: "fade", fadeIn: 1, fadeOut: 0, audio: false })];
    expect(intentSuggestions({ ...base, multiple: true, rows })).toEqual([]);
  });

  it("un pivot n'a pas de suggestion", () => {
    expect(intentSuggestions({ ...base, subject: "other" })).toEqual([]);
  });
});
