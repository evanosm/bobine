import { describe, expect, it } from "vitest";
import type { Clip, Sequence, Track } from "../bindings";
import {
  captionLines,
  captionTracks,
  generateCommands,
  mergeCommand,
  nextLine,
  shiftCommand,
  splitCommand,
  wordsBefore,
} from "./captions";
import { clip, s, track } from "./fixtures.test-utils";

function caption(id: string, start: number, text: string): Clip {
  const words = text.split(" ").map((_, i) => ({ start: s(i), end: s(i + 1) }));
  return {
    ...clip(id, "m", start, words.length),
    source: {
      type: "text",
      text,
      style: {} as never,
      reveal: { type: "static", value: 1 },
      animators: [],
      path: null,
      caption: { media: "m", source_start: 0, source_end: 0, words },
    } as never,
  };
}

function sequenceWith(...tracks: Track[]): Sequence {
  return { id: "s", fps: { num: 30, den: 1 }, width: 1920, height: 1080, tracks } as never;
}

const captions = (): Track => ({
  ...track("caps", "video", [caption("a", 1, "un deux"), caption("b", 4, "trois")]),
  role: "captions",
});

describe("captions", () => {
  it("lists the lines of the captions tracks in time order, with their words", () => {
    const sequence = sequenceWith(track("v1", "video"), captions());
    expect(captionTracks(sequence).map((t) => t.id)).toEqual(["caps"]);
    const lines = captionLines(sequence);
    expect(lines.map((l) => [l.clip.id, l.text, l.start, l.words.length])).toEqual([
      ["a", "un deux", 1, 2],
      ["b", "trois", 4, 1],
    ]);
  });

  it("counts the words finished before the caret, as the core splits them", () => {
    const text = "un deux trois";
    expect(wordsBefore(text, 0)).toBe(0);
    expect(wordsBefore(text, 1)).toBe(0); // au milieu de « un » : scinder avant lui
    expect(wordsBefore(text, 2)).toBe(1); // à la fin de « un »
    expect(wordsBefore(text, 5)).toBe(1); // au début de « deux »
    expect(wordsBefore(text, text.length)).toBe(3);
  });

  it("builds the split, merge and shift commands", () => {
    const sequence = sequenceWith(captions());
    const [first, second] = captionLines(sequence);
    if (!first || !second) throw new Error("fixture");
    expect(splitCommand(first, 1, "n")).toEqual({
      type: "SplitCaption",
      clip: "a",
      before_word: 1,
      new_id: "n",
    });
    expect(nextLine(captionLines(sequence), first)?.clip.id).toBe("b");
    expect(nextLine(captionLines(sequence), second)).toBeNull();
    expect(mergeCommand(first, second)).toEqual({ type: "MergeCaptions", first: "a", second: "b" });
    expect(shiftCommand(first.track, 15, sequence)).toEqual({
      type: "ShiftCaptions",
      track: "caps",
      delta: s(0.5),
    });
  });

  it("replaces the existing captions track in the same transaction when generating again", () => {
    const sequence = sequenceWith(captions());
    const command = { track: "new", id_prefix: "p", items: [] } as never;
    const list = generateCommands({ command }, sequence);
    expect(list.map((c) => c.type)).toEqual(["RemoveTrack", "AddCaptions", "SetCaptionStyle"]);
    expect(generateCommands({ command: null }, sequence)).toEqual([]);
  });
});
