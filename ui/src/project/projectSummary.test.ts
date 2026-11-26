import { describe, expect, it } from "vitest";
import { clip, project, s, track } from "./fixtures.test-utils";
import { coverFrame, lengthParts, sinceEdit } from "./projectSummary";

const sequenceOf = (tracks: Parameters<typeof project>[0]) => project(tracks).sequences[0] ?? null;

describe("couverture du projet", () => {
  it("prend le premier clip vidéo de la séquence, au tiers de sa durée", () => {
    const sequence = sequenceOf([
      track("v2", "video", [clip("titre", "tard", 6, 3)]),
      track("v1", "video", [clip("b", "suite", 3, 3), clip("a", "debut", 0, 3)]),
      track("a1", "audio", [clip("son", "voix", 0, 9)]),
    ]);
    expect(coverFrame(sequence)).toEqual({ media: "debut", time: s(1) });
  });

  it("ignore les clips désactivés et l'audio", () => {
    const off = { ...clip("a", "eteint", 0, 3), enabled: false };
    const sequence = sequenceOf([
      track("v1", "video", [off, clip("b", "allume", 3, 3)]),
      track("a1", "audio", [clip("son", "voix", 0, 9)]),
    ]);
    expect(coverFrame(sequence)?.media).toBe("allume");
  });

  it("n'en a pas sans clip vidéo", () => {
    expect(coverFrame(sequenceOf([track("a1", "audio", [clip("son", "voix", 0, 9)])]))).toBeNull();
    expect(coverFrame(null)).toBeNull();
  });
});

describe("durée lisible", () => {
  it("compte en secondes, puis en minutes et secondes, puis en heures", () => {
    expect(lengthParts(42)).toMatchObject({ key: "seconds", s: "42" });
    expect(lengthParts(184)).toMatchObject({ key: "minutes", m: "3", s: "04" });
    expect(lengthParts(3720)).toMatchObject({ key: "hours", h: 1, m: "02" });
  });
});

describe("dernière modification", () => {
  const now = 1_000_000_000;
  it("dit « à l'instant » sous 45 secondes", () => {
    expect(sinceEdit(now - 10_000, now)).toBeNull();
  });

  it("passe des minutes aux heures puis aux jours", () => {
    expect(sinceEdit(now - 120_000, now)).toEqual({ value: -2, unit: "minute" });
    expect(sinceEdit(now - 3 * 3_600_000, now)).toEqual({ value: -3, unit: "hour" });
    expect(sinceEdit(now - 50 * 3_600_000, now)).toEqual({ value: -2, unit: "day" });
  });
});
