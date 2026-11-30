import { describe, expect, it } from "vitest";
import type { Sequence } from "../bindings";
import { layoutClips } from "./layouts";

const clip = (id: string, start: number, source = "media") => ({
  id,
  timeline_start: start,
  source: { type: source },
});

const sequence = {
  tracks: [
    { kind: "video", role: null, clips: [clip("top", 0)] },
    { kind: "video", role: null, clips: [clip("bottom-late", 50), clip("bottom", 10)] },
    { kind: "audio", role: null, clips: [clip("sound", 0)] },
    { kind: "video", role: "captions", clips: [clip("caption", 0, "text")] },
  ],
} as unknown as Sequence;

describe("layout clips", () => {
  it("orders the picture clips from the highest track, then in time, and skips sound and captions", () => {
    const all = ["bottom", "sound", "caption", "bottom-late", "top"];
    expect(layoutClips(sequence, all)).toEqual(["top", "bottom", "bottom-late"]);
  });

  it("keeps only the selected clips", () => {
    expect(layoutClips(sequence, ["bottom"])).toEqual(["bottom"]);
    expect(layoutClips(null, ["bottom"])).toEqual([]);
  });
});
