import { describe, expect, it } from "vitest";
import { blurFillCommands, coverFactor } from "./blurFill";
import { clip, project, s, track, VIDEO_INFO } from "./fixtures.test-utils";

describe("fond flou", () => {
  it("agrandit un média vertical jusqu'à couvrir un cadre horizontal", () => {
    // 1080 x 1920 dans 1920 x 1080 : ajusté = 0,5625 ; couvrant = 1,7778 ; rapport 3,16.
    expect(coverFactor({ width: 1920, height: 1080 }, { width: 1080, height: 1920 })).toBeCloseTo(
      3.1605,
      3,
    );
    expect(coverFactor({ width: 1920, height: 1080 }, { width: 1920, height: 1080 })).toBe(1);
  });

  it("pose une copie floue sous le clip, sans son, et laisse le clip tel quel", () => {
    const base = project();
    const media = base.media[0];
    const seq = base.sequences[0];
    if (!media || !seq) throw new Error("fixture");
    media.info = { ...VIDEO_INFO, width: 1080, height: 1920, audio_streams: 1 };
    seq.tracks = [track("v1", "video", [clip("c1", media.id, 0, s(4))])];
    const types = blurFillCommands(base, ["c1"]).map((c) => c.type);
    expect(types).toEqual([
      "AddTrack",
      "AddTrack",
      "AddClip",
      "UnlinkClips",
      "DeleteClips",
      "RemoveTrack",
      "SetClipProp",
      "AddEffect",
    ]);
  });

  it("ne fait rien pour un média qui remplit déjà le cadre", () => {
    const base = project();
    const media = base.media[0];
    const seq = base.sequences[0];
    if (!media || !seq) throw new Error("fixture");
    media.info = { ...VIDEO_INFO, width: seq.width, height: seq.height };
    seq.tracks = [track("v1", "video", [clip("c1", media.id, 0, s(4))])];
    expect(blurFillCommands(base, ["c1"])).toEqual([]);
  });
});
