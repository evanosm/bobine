import { describe, expect, it } from "vitest";
import {
  middleFrame,
  nextSequenceName,
  presetFor,
  rateFromNumber,
  ratioLabel,
  settingsCommand,
  sizeLabel,
} from "./compositions";
import { clip, project, s, track } from "./fixtures.test-utils";

describe("réglages de la composition (V1)", () => {
  const sequence = project().sequences[0];
  if (!sequence) throw new Error("fixture");

  it("n'envoie que ce qui change, avec la stratégie seulement si la taille change", () => {
    expect(
      settingsCommand(sequence, {
        width: 1080,
        height: 1920,
        fps: { num: 30, den: 1 },
        conform: "fill",
      }),
    ).toEqual([
      {
        type: "SetSequenceSettings",
        width: 1080,
        height: 1920,
        fps: null,
        auto_settings: null,
        conform: "fill",
      },
    ]);
    const rate = settingsCommand(sequence, {
      width: 1920,
      height: 1080,
      fps: { num: 25, den: 1 },
      conform: "fill",
    });
    expect(rate[0]).toMatchObject({ width: null, fps: { num: 25, den: 1 }, conform: null });
  });

  it("ne propose rien si rien ne change (même cadence écrite autrement)", () => {
    expect(
      settingsCommand(sequence, {
        width: 1920,
        height: 1080,
        fps: { num: 60, den: 2 },
        conform: "fit",
      }),
    ).toEqual([]);
  });

  it("une cadence saisie à la main devient un rationnel exact", () => {
    expect(rateFromNumber(29.97)).toEqual({ num: 30000, den: 1001 });
    expect(rateFromNumber(23.976)).toEqual({ num: 24000, den: 1001 });
    expect(rateFromNumber(48)).toEqual({ num: 48, den: 1 });
    expect(rateFromNumber(12.5)).toEqual({ num: 12500, den: 1000 });
    expect(rateFromNumber(0)).toBeNull();
  });

  it("nomme les formats comme les préréglages visuels", () => {
    expect(ratioLabel(1080, 1920)).toBe("9:16");
    expect(ratioLabel(1080, 1350)).toBe("4:5");
    expect(ratioLabel(1920, 804)).toBe("2.39:1");
    expect(sizeLabel(1920, 1080)).toBe("1080p");
    expect(sizeLabel(3840, 2160)).toBe("4K");
    expect(sizeLabel(1080, 1920)).toBe("1080×1920");
    expect(presetFor(1080, 1920)?.id).toBe("vertical");
    expect(presetFor(1080, 1440)?.id).toBe("threeFour");
    expect(presetFor(1080, 1300)?.id).toBe("feed");
    expect(ratioLabel(1080, 1440)).toBe("3:4");
  });

  it("une nouvelle composition prend un nom libre", () => {
    const p = project();
    p.sequences = [...p.sequences, { ...sequence, id: "b", name: "Composition 2" }];
    expect(nextSequenceName(p, "Composition")).toBe("Composition 3");
  });
});

describe("vignette d'un projet récent", () => {
  it("prend l'image du milieu de la séquence sur la piste vidéo du haut", () => {
    const p = project([
      track("v2", "video", [clip("titre", "m", 0, 2)]),
      track("v1", "video", [clip("a", "m", 0, 4), clip("b", "m", 4, 6)]),
    ]);
    // Milieu à 5 s : la piste du haut est vide là, le clip « b » montre 1 s de son média.
    expect(middleFrame(p)).toEqual({ media: "m", time: s(1) });
  });

  it("n'en a pas pour une séquence vide", () => {
    expect(middleFrame(project())).toBeNull();
  });
});
