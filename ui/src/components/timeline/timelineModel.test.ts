import { describe, expect, it } from "vitest";
import type { Clip, Sequence, Track } from "../../bindings";
import { FLICKS_PER_SECOND } from "../../time";
import { DEFAULT_TRACK_HEIGHT, GROUP_ICON_SIZE, layoutRows, type View } from "./geometry";
import { groupIconPress, groupIconTip, trackCodes } from "./timelineModel";

const s = (seconds: number) => seconds * FLICKS_PER_SECOND;

function clip(id: string, source: Clip["source"], start: number, duration: number): Clip {
  return {
    id,
    source,
    timeline_start: s(start),
    source_in: 0,
    duration: s(duration),
    enabled: true,
    props: {},
  } as unknown as Clip;
}

function rows() {
  const group = clip("g", { type: "group" } as unknown as Clip["source"], 0, 5);
  const child = clip("a", { type: "media", id: "m" }, 0, 3);
  child.props.parent = "g";
  const tracks = [
    { id: "v2", kind: "video", clips: [group] },
    { id: "v1", kind: "video", clips: [child] },
  ] as unknown as Track[];
  return layoutRows({ tracks } as unknown as Sequence, {}, new Set());
}

const view: View = { pxPerSecond: 100, scrollX: 0, scrollY: 0 };
const iconY = (r: ReturnType<typeof rows>) =>
  (r[1]?.top ?? 0) + DEFAULT_TRACK_HEIGHT.video - 8 - GROUP_ICON_SIZE / 2;

describe("clic sur l'icône de groupe d'un enfant (0.6-G)", () => {
  it("l'outil Sélection sélectionne le groupe", () => {
    const r = rows();
    expect(groupIconPress(r, view, 12, iconY(r), "select")).toBe("g");
  });

  it("un autre outil, ou un clic à côté, suit le chemin habituel", () => {
    const r = rows();
    expect(groupIconPress(r, view, 12, iconY(r), "blade")).toBeNull();
    expect(groupIconPress(r, view, 150, iconY(r), "select")).toBeNull();
  });

  it("l'infobulle nomme le groupe", () => {
    const r = rows();
    expect(groupIconTip(r, view, 12, iconY(r))).toBeTruthy();
    expect(groupIconTip(r, view, 150, iconY(r))).toBeNull();
  });
});

describe("codes des pistes (en-têtes des Pistes)", () => {
  it("numérote la vidéo du bas vers le haut et l'audio du haut vers le bas", () => {
    const codes = trackCodes([
      { id: "t", kind: "video" },
      { id: "v", kind: "video" },
      { id: "a", kind: "audio" },
      { id: "m", kind: "audio" },
    ]);
    expect([...codes.entries()]).toEqual([
      ["t", "V2"],
      ["v", "V1"],
      ["a", "A1"],
      ["m", "A2"],
    ]);
  });
});
