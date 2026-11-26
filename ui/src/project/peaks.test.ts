import { describe, expect, it } from "vitest";
import { levelFor, peakLevels } from "./peaks";

describe("niveaux de détail d'une waveform", () => {
  it("chaque niveau garde le min des min et le max des max de deux seaux", () => {
    const base = { bucketsPerSecond: 4, peaks: Int8Array.from([-10, 5, -3, 20, -50, 1, 0, 2]) };
    const levels = peakLevels(base);
    expect(levels[1]?.bucketsPerSecond).toBe(2);
    expect(Array.from(levels[1]?.peaks ?? [])).toEqual([-10, 20, -50, 2]);
    expect(Array.from(levels[2]?.peaks ?? [])).toEqual([-50, 20]);
  });

  it("le niveau choisi garde au moins un seau par pixel", () => {
    const base = { bucketsPerSecond: 100, peaks: new Int8Array(2000) };
    const levels = peakLevels(base);
    expect(levelFor(levels, 40)?.bucketsPerSecond).toBe(50);
    expect(levelFor(levels, 200)?.bucketsPerSecond).toBe(100);
    expect(levelFor(levels, 1)?.bucketsPerSecond).toBeGreaterThanOrEqual(1);
  });
});
