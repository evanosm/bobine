import { describe, expect, it } from "vitest";
import type { Clip, Sequence, Track } from "../bindings";
import { closeGapRange, gapAt } from "./editing";

// Fixtures réduites aux champs lus par `gapAt` et `closeGapRange`.
const clip = (id: string, start: number, duration: number, link: string | null = null) =>
  ({ id, timeline_start: start, duration, link }) as unknown as Clip;
const track = (id: string, clips: Clip[]) => ({ id, clips }) as unknown as Track;
const sequence = (tracks: Track[]) => ({ tracks }) as unknown as Sequence;

describe("gapAt", () => {
  const v1 = track("v1", [clip("a", 0, 10), clip("b", 20, 10)]);

  it("finds the empty space between two clips", () => {
    expect(gapAt(v1, 15)).toEqual({ track: "v1", start: 10, end: 20 });
  });

  it("treats the space before the first clip as a gap", () => {
    expect(gapAt(track("v1", [clip("a", 5, 10)]), 2)).toEqual({ track: "v1", start: 0, end: 5 });
  });

  it("returns nothing on a clip or after the last clip", () => {
    expect(gapAt(v1, 5)).toBeNull();
    expect(gapAt(v1, 40)).toBeNull();
  });
});

describe("closeGapRange", () => {
  it("closes the gap on its track and on the tracks linked to what follows", () => {
    const seq = sequence([
      track("v1", [clip("a", 0, 10, "l1"), clip("b", 20, 10, "l2")]),
      track("a1", [clip("a.a", 0, 10, "l1"), clip("b.a", 20, 10, "l2")]),
      track("a2", [clip("music", 0, 50)]),
    ]);
    expect(closeGapRange(seq, { track: "v1", start: 10, end: 20 })).toEqual({
      tracks: ["v1", "a1"],
      start: 10,
      end: 20,
    });
  });

  it("shrinks the range to what is empty on every linked track", () => {
    const seq = sequence([
      track("v1", [clip("a", 0, 10), clip("b", 20, 10, "l2")]),
      track("a1", [clip("x", 0, 14), clip("b.a", 20, 10, "l2")]),
    ]);
    expect(closeGapRange(seq, { track: "v1", start: 10, end: 20 })).toEqual({
      tracks: ["v1", "a1"],
      start: 14,
      end: 20,
    });
  });

  it("refuses when a linked track has no empty space there", () => {
    const seq = sequence([
      track("v1", [clip("a", 0, 10), clip("b", 20, 10, "l2")]),
      track("a1", [clip("x", 5, 15), clip("b.a", 20, 10, "l2")]),
    ]);
    expect(closeGapRange(seq, { track: "v1", start: 10, end: 20 })).toBeNull();
  });
});
