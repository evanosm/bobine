import { describe, expect, it } from "vitest";
import { FLICKS_PER_SECOND, formatTimecode, frameToFlicks, secondsToFrame } from "./time";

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
