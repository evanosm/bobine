import { describe, expect, it } from "vitest";
import defaults from "../../actions/default-shortcuts.json";
import { contextEntries } from "./ContextBar";

describe("barre contextuelle (V0)", () => {
  it("garde 7 boutons au plus, le reste va dans « … »", () => {
    for (const hasClip of [false, true]) {
      for (const hasAudio of [false, true]) {
        const { main } = contextEntries(hasClip, hasAudio);
        expect(main.length).toBeGreaterThan(0);
        expect(main.length).toBeLessThanOrEqual(7);
      }
    }
  });

  it("sans sélection : couper, texte et silences ; avec un clip : ses actions", () => {
    const ids = (hasClip: boolean, hasAudio = false) =>
      contextEntries(hasClip, hasAudio).main.map((e) => (e.kind === "action" ? e.id : e.kind));
    expect(ids(false)).toEqual(["timeline.cut", "text.add", "ai.removeSilences"]);
    // Même geste que Suppr (audit P0-1) : le bouton suit le réglage, l'autre façon est dans « … ».
    expect(ids(true)).toContain("edit.delete");
    expect(contextEntries(true, false).more).toContain("edit.rippleDelete");
    expect(ids(true, true)).toContain("volume");
    expect(ids(true, false)).not.toContain("volume");
  });

  it("Vitesse et Fondu ouvrent leur onglet (V4) ; pas de vitesse pour un texte seul", () => {
    const kinds = (hasMedia: boolean, hasGraphic = false) =>
      contextEntries(true, false, hasGraphic, hasMedia).main.map((e) => e.kind);
    expect(kinds(true)).toEqual(expect.arrayContaining(["speed", "fade"]));
    expect(kinds(false, true)).not.toContain("speed");
    expect(contextEntries(true, true, true, true).main.length).toBeLessThanOrEqual(7);
  });

  it("tête de lecture dans le clip : « Garder jusqu'ici » et « Garder à partir d'ici » (P1-5)", () => {
    const ids = (inside: boolean) =>
      contextEntries(true, true, true, true, inside).main.map((e) =>
        e.kind === "action" ? e.id : e.kind,
      );
    expect(ids(true)).toEqual(
      expect.arrayContaining(["timeline.rippleTrimEnd", "timeline.rippleTrimStart"]),
    );
    expect(ids(true).length).toBeLessThanOrEqual(7);
    expect(ids(false)).not.toContain("timeline.rippleTrimEnd");
  });

  it("un texte sélectionné ouvre son onglet depuis la barre (V3)", () => {
    const kinds = contextEntries(true, false, true).main.map((e) => e.kind);
    expect(kinds).toContain("text");
    expect(contextEntries(true, false, false).main.map((e) => e.kind)).not.toContain("text");
  });

  it("n'utilise que des actions qui existent déjà (déclarées avec un raccourci ou au registre)", () => {
    const known = new Set([
      ...Object.keys(defaults),
      "ai.removeSilences",
      "edit.copy",
      "timeline.toggleLink",
      "text.add",
    ]);
    for (const hasClip of [false, true]) {
      const { main, more } = contextEntries(hasClip, true);
      for (const entry of main) if (entry.kind === "action") expect(known).toContain(entry.id);
      for (const id of more) expect(known).toContain(id);
    }
  });
});
