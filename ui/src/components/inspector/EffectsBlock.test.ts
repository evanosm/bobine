import { describe, expect, it } from "vitest";
import { formatNumber } from "../../lib/format";
import { unitDisplay } from "./EffectsBlock";

/** Texte affiché dans le champ pour une valeur de modèle. */
function shown(unit: Parameters<typeof unitDisplay>[0], value: number): string {
  const d = unitDisplay(unit);
  return `${formatNumber(value * d.scale, d.precision)} ${d.unit}`.trim();
}

describe("unitDisplay", () => {
  it("l'intensité d'un filtre neuf (fraction 1) s'affiche à 100 %", () => {
    expect(shown("fraction", 1)).toBe("100 %");
  });

  it("une fraction à 0,25 s'affiche à 25 % et un pourcentage déjà en % reste tel quel", () => {
    expect(shown("fraction", 0.25)).toBe("25 %");
    expect(shown("percent", 40)).toBe("40 %");
  });

  it("un réglage signé de -1 à 1 s'affiche de -100 à 100", () => {
    expect(shown("signed", -1)).toBe("-100");
  });
});
