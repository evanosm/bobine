import { describe, expect, it } from "vitest";
import type { AddClip, AddTrack, MediaAsset, Project } from "../bindings";
import { clip, project, s, track, VIDEO_INFO } from "./fixtures.test-utils";
import { placeMediaBatch } from "./placement";

const music: MediaAsset = {
  id: "song",
  path: "C:/son.mp3",
  fingerprint: "s",
  info: { ...VIDEO_INFO, kind: "audio", duration: s(4), width: 0, height: 0, audio_streams: 1 },
  ranges: [],
};

function withMedia(p: Project): Project {
  return {
    ...p,
    media: [
      ...p.media,
      { ...music, id: "m2", path: "C:/rush/b.mp4", info: { ...VIDEO_INFO, duration: s(6) } },
      music,
    ],
  };
}

let n = 0;
const ids = () => `id${++n}`;
const adds = (list: { type: string }[]) =>
  list.filter((c): c is AddClip & { type: "AddClip" } => c.type === "AddClip");
const tracks = (list: { type: string }[]) =>
  list.filter((c): c is AddTrack & { type: "AddTrack" } => c.type === "AddTrack");

describe("plusieurs médias déposés sur la timeline", () => {
  it("sont posés bout à bout sur la piste visée quand elle est libre", () => {
    const p = withMedia(project());
    const placed = placeMediaBatch(p, ["m", "m2"], s(2), ids, "v1");
    expect(tracks(placed.commands)).toHaveLength(0);
    expect(adds(placed.commands).map((c) => [c.media, c.track, c.at, c.mode])).toEqual([
      ["m", "v1", s(2), "free"],
      ["m2", "v1", s(12), "free"],
    ]);
  });

  it("créent une nouvelle piste au lieu d'écraser ou de décaler un clip", () => {
    const p = withMedia(
      project([track("v1", "video", [clip("c", "m", 5, 3)]), track("a1", "audio")]),
    );
    const placed = placeMediaBatch(p, ["m", "m2"], s(0), ids, "v1");
    const video = tracks(placed.commands).find((t) => t.kind === "video");
    expect(video).toBeDefined();
    expect(placed.newTrack).toBe(true);
    expect(adds(placed.commands).every((c) => c.track === video?.id && c.mode === "free")).toBe(
      true,
    );
  });

  it("ajoutent une piste audio quand le son de la vidéo n'a pas de place", () => {
    const p = withMedia(
      project([track("v1", "video"), track("a1", "audio", [clip("x", "m", 0, 30)])]),
    );
    const placed = placeMediaBatch(p, ["m"], s(0), ids, "v1");
    expect(tracks(placed.commands).map((t) => t.kind)).toEqual(["audio"]);
  });

  it("mettent un son sur une piste audio, à la suite des vidéos", () => {
    const p = withMedia(project());
    const placed = placeMediaBatch(p, ["m", "song"], s(0), ids, "v1");
    expect(adds(placed.commands).map((c) => [c.media, c.track, c.at])).toEqual([
      ["m", "v1", s(0)],
      ["song", "a1", s(10)],
    ]);
  });
});
