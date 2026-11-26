import { describe, expect, it, vi } from "vitest";

// Aucune IPC dans les tests.
vi.mock("../bindings", () => ({ commands: {}, events: {} }));

import type { MediaRange } from "../bindings";
import { project, s } from "./fixtures.test-utils";
import { rangeStep } from "./rangePlay";
import { markHitCommand, rangeToMarkedCommand, resizeRangeCommand } from "./source";

const ids = () => "new";
const range = (id: string, kind: MediaRange["kind"], start: number, end: number): MediaRange => ({
  id,
  kind,
  start: s(start),
  end: s(end),
  label: "bien",
});

describe("résultat de recherche et plages du moniteur source", () => {
  it("un passage trouvé pose les points I/O exactement sur lui", () => {
    expect(markHitCommand(project(), { media: "m", start: s(2), end: s(4) }, ids)).toEqual({
      type: "SetMediaRange",
      media: "m",
      id: "new",
      kind: "marked",
      start: s(2),
      end: s(4),
      label: null,
    });
  });

  it("un passage trouvé réutilise la plage I/O déjà posée (une seule par média)", () => {
    const p = project(undefined, [range("io", "marked", 1, 3)]);
    expect(markHitCommand(p, { media: "m", start: s(5), end: s(6) }, ids)).toMatchObject({
      id: "io",
    });
  });

  it("un passage vide ou d'un média inconnu ne pose rien", () => {
    expect(markHitCommand(project(), { media: "m", start: s(2), end: s(2) }, ids)).toBeNull();
    expect(markHitCommand(project(), { media: "?", start: s(2), end: s(4) }, ids)).toBeNull();
  });

  it("glisser le bord d'une plage garde son id, son type et sa note", () => {
    const favorite = range("f1", "favorite", 2, 6);
    const p = project(undefined, [favorite]);
    expect(resizeRangeCommand(p, "m", favorite, "end", 8)).toMatchObject({
      id: "f1",
      kind: "favorite",
      label: "bien",
      start: s(2),
      end: s(8),
    });
  });

  it("le bord ne dépasse jamais l'autre bord : il reste au moins une image", () => {
    const favorite = range("f1", "favorite", 2, 6);
    const p = project(undefined, [favorite]);
    const command = resizeRangeCommand(p, "m", favorite, "start", 9);
    expect(command).toMatchObject({ type: "SetMediaRange" });
    if (command?.type === "SetMediaRange") expect(command.start).toBeLessThan(command.end);
  });

  it("déposer le bord où il est déjà ne crée aucune étape d'annulation", () => {
    const favorite = range("f1", "favorite", 2, 6);
    expect(resizeRangeCommand(project(undefined, [favorite]), "m", favorite, "end", 6)).toBeNull();
  });

  it("double-clic sur une plage : ses bords deviennent les points I/O", () => {
    const rejected = range("x1", "rejected", 3, 5);
    const p = project(undefined, [rejected]);
    expect(rangeToMarkedCommand(p, "m", rejected, ids)).toMatchObject({
      kind: "marked",
      start: s(3),
      end: s(5),
    });
  });
});

describe("lecture de la plage I/O et boucle", () => {
  const bounds = { start: 2, end: 6 };

  it("continue avant la fin de la plage", () => {
    expect(rangeStep(5.9, bounds, false)).toBe("continue");
  });

  it("s'arrête à la sortie sans boucle", () => {
    expect(rangeStep(6, bounds, false)).toBe("stop");
  });

  it("revient à l'entrée avec la boucle", () => {
    expect(rangeStep(6.01, bounds, true)).toBe("restart");
  });

  it("sans plage ni boucle, rien ne s'arrête", () => {
    expect(rangeStep(100, null, false)).toBe("continue");
  });
});
