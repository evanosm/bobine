import { describe, expect, it, vi } from "vitest";

// Aucune IPC dans les tests.
vi.mock("../bindings", () => ({ commands: {}, events: {} }));

import { nextPlayhead } from "./playhead";

describe("tête de lecture à l'arrêt", () => {
  it("garde le même objet quand rien ne bouge (aucun rendu des abonnés)", () => {
    const current = { seconds: 2, playing: false };
    expect(nextPlayhead(current, 2, false)).toBe(current);
  });

  it("donne un nouvel état quand la position ou la lecture change", () => {
    const current = { seconds: 2, playing: false };
    expect(nextPlayhead(current, 3, false)).toEqual({ seconds: 3, playing: false });
    expect(nextPlayhead(current, 2, true)).toEqual({ seconds: 2, playing: true });
  });
});
