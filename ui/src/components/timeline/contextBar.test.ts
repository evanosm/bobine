import { describe, expect, it } from "vitest";
import defaults from "../../actions/default-shortcuts.json";
import { contextEntries, withoutMiniBar } from "./ContextBar";

/** Tous les boutons de la barre : fixes, puis liés à la sélection. */
function all(
  hasClip: boolean,
  hasAudio = false,
  hasGraphic = false,
  hasMedia = !hasGraphic,
  playheadInside = false,
) {
  const { common, selection } = contextEntries(
    hasClip,
    hasAudio,
    hasGraphic,
    hasMedia,
    playheadInside,
  );
  return [...common, ...selection];
}

const idOf = (e: ReturnType<typeof all>[number]) => (e.kind === "action" ? e.id : e.kind);

describe("barre contextuelle (V0)", () => {
  it("les boutons fixes sont les mêmes avec ou sans sélection (rien ne saute)", () => {
    const ids = (hasClip: boolean) => contextEntries(hasClip, true).common.map(idOf);
    expect(ids(false)).toEqual(["timeline.cut", "text.add", "ai.removeSilences"]);
    expect(ids(true)).toEqual(ids(false));
  });

  it("garde 6 boutons de sélection au plus, le reste va dans « … »", () => {
    for (const hasAudio of [false, true]) {
      expect(contextEntries(true, hasAudio, true, true).selection.length).toBeLessThanOrEqual(6);
      expect(contextEntries(true, hasAudio, true, true, true).selection.length).toBeLessThanOrEqual(
        6,
      );
    }
  });

  it("sans sélection : aucun bouton de clip ; avec un clip : ses actions s'ajoutent", () => {
    expect(contextEntries(false, false).selection).toEqual([]);
    const ids = (hasAudio: boolean) => contextEntries(true, hasAudio).selection.map(idOf);
    // Même geste que Suppr (audit P0-1) : le bouton suit le réglage, l'autre façon est dans « … ».
    expect(ids(false)).toContain("edit.delete");
    expect(contextEntries(true, false).more).toContain("edit.rippleDelete");
    expect(ids(true)).toContain("volume");
    expect(ids(false)).not.toContain("volume");
  });

  it("Vitesse et Fondu ouvrent leur onglet (V4) ; pas de vitesse pour un texte seul", () => {
    const kinds = (hasMedia: boolean, hasGraphic = false) =>
      all(true, false, hasGraphic, hasMedia).map((e) => e.kind);
    expect(kinds(true)).toEqual(expect.arrayContaining(["speed", "fade"]));
    expect(kinds(false, true)).not.toContain("speed");
  });

  it("tête de lecture dans le clip : « Garder jusqu'ici » et « Garder à partir d'ici » (P1-5)", () => {
    const ids = (inside: boolean) => all(true, true, true, true, inside).map(idOf);
    expect(ids(true)).toEqual(
      expect.arrayContaining(["timeline.rippleTrimEnd", "timeline.rippleTrimStart"]),
    );
    expect(ids(false)).not.toContain("timeline.rippleTrimEnd");
  });

  it("un texte sélectionné ouvre son onglet depuis la barre (V3)", () => {
    expect(all(true, false, true).map((e) => e.kind)).toContain("text");
    expect(all(true, false, false).map((e) => e.kind)).not.toContain("text");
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
      for (const entry of all(hasClip, true)) {
        if (entry.kind === "action") expect(known).toContain(entry.id);
      }
      for (const id of contextEntries(hasClip, true).more) expect(known).toContain(id);
    }
  });
});

describe("barre contextuelle et mini-barre du viewer (Scène)", () => {
  it("Vitesse et Fondu d'une vidéo ne sont qu'une fois : dans la mini-barre", () => {
    const { selection } = contextEntries(true, true, false, true, false);
    const kept = withoutMiniBar(selection, ["cut", "speed", "fade"]).map(idOf);
    expect(kept).not.toContain("speed");
    expect(kept).not.toContain("fade");
    // Le son garde son volume, la suppression reste.
    expect(kept).toContain("volume");
    expect(kept).toContain("edit.delete");
  });

  it("le Style d'un texte quitte la barre quand la mini-barre le montre, rien ne part sans elle", () => {
    const { selection } = contextEntries(true, false, true, false, false);
    expect(withoutMiniBar(selection, ["style", "animate"]).map(idOf)).not.toContain("text");
    expect(withoutMiniBar(selection, [])).toEqual(selection);
  });
});
