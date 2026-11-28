import { describe, expect, it } from "vitest";
import {
  approach,
  nextEstimate,
  remainingLabel,
  remainingSeconds,
  stageKey,
} from "./transcribeProgress";

const start = nextEstimate(null, "transcribing", 0, 0);

describe("temps restant de la transcription", () => {
  it("ne donne rien avant quelques pour cent et quelques secondes", () => {
    expect(remainingSeconds(nextEstimate(start, "transcribing", 0.02, 20_000), 0.02)).toBeNull();
    expect(remainingSeconds(nextEstimate(start, "transcribing", 0.5, 3_000), 0.5)).toBeNull();
  });

  it("estime le reste d'après la vitesse moyenne depuis le début", () => {
    const estimate = nextEstimate(start, "transcribing", 0.25, 30_000);
    expect(remainingSeconds(estimate, 0.25)).toBeCloseTo(90);
  });

  it("lisse une vitesse qui change au lieu de sauter", () => {
    const first = nextEstimate(start, "transcribing", 0.25, 30_000);
    // Tranche plus lente : la mesure brute passerait de 120 s à 200 s par unité.
    const second = nextEstimate(first, "transcribing", 0.3, 60_000);
    expect(second.secondsPerUnit).toBeCloseTo(136);
  });

  it("repart de zéro quand l'étape change", () => {
    const estimate = nextEstimate(start, "transcribing", 0.25, 30_000);
    expect(nextEstimate(estimate, "aligning", 0, 31_000).secondsPerUnit).toBeNull();
    expect(remainingSeconds(nextEstimate(estimate, "aligning", 0, 31_000), 0)).toBeNull();
  });

  it("ne descend jamais sous zéro", () => {
    const estimate = nextEstimate(start, "transcribing", 0.25, 30_000);
    expect(remainingSeconds(estimate, 1)).toBe(0);
  });
});

describe("libellés", () => {
  it("arrondit le temps restant vers le haut, par dizaines de secondes puis par minutes", () => {
    expect(remainingLabel(4)).toEqual({ key: "transcribeStatus.remainingSoon", count: 0 });
    expect(remainingLabel(41)).toEqual({ key: "transcribeStatus.remainingSeconds", count: 50 });
    expect(remainingLabel(100)).toEqual({ key: "transcribeStatus.remainingMinutes", count: 2 });
    expect(remainingLabel(121)).toEqual({ key: "transcribeStatus.remainingMinutes", count: 3 });
  });

  it("donne un libellé à chaque étape, et un par défaut avant la première", () => {
    expect(stageKey("preparing")).toBe("transcribeStatus.stage.preparing");
    expect(stageKey("aligning")).toBe("transcribeStatus.stage.aligning");
    expect(stageKey(null)).toBe("transcribeStatus.stage.waiting");
  });
});

describe("avancement affiché", () => {
  it("rejoint la valeur reçue sans la dépasser", () => {
    let shown = 0.2;
    for (let i = 0; i < 200; i++) shown = approach(shown, 0.5, 16);
    expect(shown).toBeLessThanOrEqual(0.5);
    expect(shown).toBeGreaterThan(0.49);
  });

  it("ne recule jamais quand la valeur reçue est plus basse", () => {
    expect(approach(0.6, 0.4, 16)).toBe(0.6);
  });
});
