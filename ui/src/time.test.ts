import { describe, expect, it } from "vitest";
import {
  FLICKS_PER_SECOND,
  formatTimecode,
  frameMs,
  frameToFlicks,
  loopFrameCount,
  loopPeriodMs,
  loopTimes,
  secondsToFrame,
} from "./time";

const fps30 = { num: 30, den: 1 };
const ntsc = { num: 30000, den: 1001 };

describe("time", () => {
  it("frame 30 at 30 fps starts exactly at one second", () => {
    expect(frameToFlicks(30, fps30)).toBe(FLICKS_PER_SECOND);
  });

  it("NTSC frames land on whole flicks", () => {
    expect(Number.isInteger(frameToFlicks(1, ntsc))).toBe(true);
    expect(frameToFlicks(30000, ntsc)).toBe(1001 * FLICKS_PER_SECOND);
  });

  it("a position slightly off a frame boundary rounds to that frame", () => {
    expect(secondsToFrame(0.999_999, fps30)).toBe(30);
  });

  it("timecode shows hours, minutes, seconds and frames", () => {
    expect(formatTimecode(61.5, fps30)).toBe("00:01:01:15");
    expect(formatTimecode(0, fps30)).toBe("00:00:00:00");
    expect(formatTimecode(3725, fps30)).toBe("01:02:05:00");
  });
});

describe("boucles d'aperçu à la cadence de la séquence", () => {
  const ntsc = { num: 24000, den: 1001 };
  const rate = (n: number) => ({ num: n, den: 1 });

  it("une image par image de séquence : nombre d'images de 1,6 s à 23,976, 25, 30 et 60", () => {
    expect(loopFrameCount(ntsc, 1.6, 96)).toBe(38);
    expect(loopFrameCount(rate(25), 1.6, 96)).toBe(40);
    expect(loopFrameCount(rate(30), 1.6, 96)).toBe(48);
    expect(loopFrameCount(rate(60), 1.6, 96)).toBe(96);
  });

  it("plafonne le nombre d'images rendues, jamais moins d'une", () => {
    expect(loopFrameCount(rate(60), 1.6, 48)).toBe(48);
    expect(loopFrameCount(rate(30), 0, 48)).toBe(1);
  });

  it("la durée d'une image vaut 1/fps", () => {
    expect(frameMs(ntsc)).toBeCloseTo(41.7083, 4);
    expect(frameMs(rate(25))).toBe(40);
    expect(frameMs(rate(30))).toBeCloseTo(33.3333, 4);
    expect(frameMs(rate(60))).toBeCloseTo(16.6667, 4);
  });

  it("les instants sont espacés d'une frame exacte, à 23,976 comme à 60", () => {
    expect(loopTimes(rate(25), 3)).toEqual([0, 28_224_000, 56_448_000]);
    expect(loopTimes(rate(60), 2, 6)).toEqual([70_560_000, 82_320_000]);
    expect(loopTimes(ntsc, 2)).toEqual([0, frameToFlicks(1, ntsc)]);
    expect(frameToFlicks(1, ntsc)).toBe(29_429_400);
  });

  it("la période d'une boucle de lecture est un nombre entier d'images", () => {
    expect(loopPeriodMs(rate(25), 1.5)).toBe(1520);
    expect(loopPeriodMs(ntsc, 2) / frameMs(ntsc)).toBe(48);
  });
});
