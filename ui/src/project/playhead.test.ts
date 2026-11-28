import { describe, expect, it, vi } from "vitest";

// Aucune IPC dans les tests.
vi.mock("../bindings", () => ({ commands: {}, events: {} }));

import { MAX_LEAD_SECONDS, nextPlayhead, smoothedSeconds } from "./playhead";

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

describe("tête extrapolée entre deux positions du moteur", () => {
  it("avance à l'horloge entre deux positions neuves, plafonnée, sans reculer", () => {
    // Moteur à 60 Hz sur un écran 120 Hz : la même position revient une image sur deux.
    const a = smoothedSeconds(10, 10, true, 1000);
    expect(a).toBe(10);
    const b = smoothedSeconds(a, 10, true, 1008);
    expect(b).toBeCloseTo(10.008, 6);
    const c = smoothedSeconds(b, 10.0167, true, 1016.7);
    expect(c).toBeGreaterThanOrEqual(b);
    // Moteur en attente : l'avance est plafonnée.
    expect(smoothedSeconds(c, 10.0167, true, 1500)).toBeCloseTo(10.0167 + MAX_LEAD_SECONDS, 6);
  });

  it("suit le moteur tel quel à l'arrêt et après un saut", () => {
    expect(smoothedSeconds(12, 5, true, 2000)).toBe(5);
    expect(smoothedSeconds(5.02, 5, false, 2010)).toBe(5);
  });
});
