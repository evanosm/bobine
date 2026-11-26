import { describe, expect, it, vi } from "vitest";

// Aucune IPC dans les tests.
vi.mock("../bindings", () => ({ commands: {}, events: {} }));

import type { MediaRange } from "../bindings";
import { project, s } from "./fixtures.test-utils";
import { placeMediaCommands } from "./placement";
import { markCommand, targetRange, toggleHitFavoriteCommands, toggleRangeCommands } from "./source";

const ids = () => {
  let n = 0;
  return () => `id${++n}`;
};

const range = (id: string, kind: MediaRange["kind"], start: number, end: number): MediaRange => ({
  id,
  kind,
  start: s(start),
  end: s(end),
  label: "",
});

describe("points I/O sur le média (moniteur source, V1)", () => {
  it("I pose l'entrée sur une image du média et garde la sortie à la fin", () => {
    // Média à 25 i/s : 2,01 s tombe sur l'image 50 (2 s).
    expect(markCommand(project(), "m", "in", 2.01, ids())).toEqual({
      type: "SetMediaRange",
      media: "m",
      id: "id1",
      kind: "marked",
      start: s(2),
      end: s(10),
      label: null,
    });
  });

  it("O garde l'entrée existante et réutilise la même plage", () => {
    const p = project(undefined, [range("io", "marked", 2, 10)]);
    expect(markCommand(p, "m", "out", 6, ids())).toMatchObject({
      id: "io",
      start: s(2),
      end: s(6),
    });
  });

  it("une sortie avant l'entrée ramène l'entrée au début du média", () => {
    const p = project(undefined, [range("io", "marked", 5, 8)]);
    expect(markCommand(p, "m", "out", 3, ids())).toMatchObject({ start: 0, end: s(3) });
  });
});

describe("favoris et rejets (F, X)", () => {
  it("visent les points I/O, sinon le média entier", () => {
    expect(targetRange(project(), "m")).toEqual({ start: 0, end: s(10) });
    const p = project(undefined, [range("io", "marked", 1, 3)]);
    expect(targetRange(p, "m")).toEqual({ start: s(1), end: s(3) });
  });

  it("F marque la plage, un second F la retire", () => {
    const first = toggleRangeCommands(project(), "m", "favorite", ids());
    expect(first).toEqual([
      {
        type: "SetMediaRange",
        media: "m",
        id: "id1",
        kind: "favorite",
        start: 0,
        end: s(10),
        label: null,
      },
    ]);
    const marked = project(undefined, [range("f1", "favorite", 0, 10)]);
    expect(toggleRangeCommands(marked, "m", "favorite", ids())).toEqual([
      { type: "RemoveMediaRange", media: "m", id: "f1" },
    ]);
  });

  it("X sur une plage favorite la change en rejet (même id)", () => {
    const p = project(undefined, [range("f1", "favorite", 0, 10)]);
    expect(toggleRangeCommands(p, "m", "rejected", ids())).toMatchObject([
      { type: "SetMediaRange", id: "f1", kind: "rejected" },
    ]);
  });
});

describe("poser la plage choisie (`,` et `.`)", () => {
  it("pose seulement la plage I/O du média", () => {
    const list = placeMediaCommands(project(), "m", s(4), "free", ids(), undefined, {
      start: s(2),
      end: s(5),
    });
    expect(list.at(-1)).toMatchObject({
      type: "AddClip",
      at: s(4),
      source_in: s(2),
      duration: s(3),
    });
  });
});

describe("étoile d'un passage trouvé (panneau Recherche)", () => {
  const hit = { media: "m", start: s(2), end: s(4) };

  it("pose un favori sur le passage avec la requête comme nom", () => {
    expect(toggleHitFavoriteCommands(project(), hit, "bonjour", ids())).toEqual([
      {
        type: "SetMediaRange",
        media: "m",
        id: "id1",
        kind: "favorite",
        start: s(2),
        end: s(4),
        label: "bonjour",
      },
    ]);
  });

  it("un second clic retire le favori au lieu de créer un doublon", () => {
    const p = project(undefined, [range("f1", "favorite", 2, 4)]);
    expect(toggleHitFavoriteCommands(p, hit, "bonjour", ids())).toEqual([
      { type: "RemoveMediaRange", media: "m", id: "f1" },
    ]);
  });
});
