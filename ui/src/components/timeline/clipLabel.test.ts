import { describe, expect, it } from "vitest";
import type { Track } from "../../bindings";
import { clip, track } from "../../project/fixtures.test-utils";
import { fitLabel, linkedToVideo, withoutExtension } from "./draw";
import type { Row } from "./geometry";

/** Contexte factice : 6 px par caractère. */
function fakeContext(): CanvasRenderingContext2D {
  return {
    font: "600 12px Satoshi, sans-serif",
    measureText: (text: string) => ({ width: text.length * 6 }),
  } as unknown as CanvasRenderingContext2D;
}

describe("nom d'un clip sur la timeline", () => {
  it("le nom du média s'affiche sans son extension", () => {
    expect(withoutExtension("interview_01.mp4")).toBe("interview_01");
    expect(withoutExtension("plan.large.mov")).toBe("plan.large");
    expect(withoutExtension(".cache")).toBe(".cache");
    expect(withoutExtension("sans extension")).toBe("sans extension");
  });

  it("un nom trop long est coupé avec « … » sans dépasser la place", () => {
    const ctx = fakeContext();
    expect(fitLabel(ctx, "court", 100)).toBe("court");
    const cut = fitLabel(ctx, "un nom vraiment très long", 60);
    expect(cut?.endsWith("…")).toBe(true);
    expect((cut?.length ?? 0) * 6).toBeLessThanOrEqual(60);
  });

  it("un clip trop court ne montre pas de nom", () => {
    expect(fitLabel(fakeContext(), "interview", 18)).toBeNull();
    expect(fitLabel(fakeContext(), "interview", 0)).toBeNull();
  });
});

describe("son lié à une vidéo", () => {
  const row = (t: Track): Row => ({ track: t, top: 0, height: 60, lanes: [] });
  it("ne répète pas le nom d'un son lié à une vidéo, garde celui d'un son indépendant", () => {
    const video = { ...clip("v", "m", 0, 4), link: "l1" };
    const linked = { ...clip("a", "m", 0, 4), link: "l1" };
    const alone = clip("b", "musique", 4, 4);
    const rows = [row(track("v1", "video", [video])), row(track("a1", "audio", [linked, alone]))];
    expect(linkedToVideo(rows, linked)).toBe(true);
    expect(linkedToVideo(rows, alone)).toBe(false);
  });
});
