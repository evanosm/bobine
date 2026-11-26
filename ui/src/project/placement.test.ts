import { describe, expect, it } from "vitest";
import type { Clip, MediaInfo, Project, Track } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import { onePerLinkGroup, placeMediaCommands } from "./placement";

const s = (seconds: number) => seconds * FLICKS_PER_SECOND;

function clip(id: string, start: number, duration: number, link: string | null = null): Clip {
  return {
    id,
    source: { type: "media", id: "m" },
    link,
    timeline_start: s(start),
    source_in: 0,
    duration: s(duration),
    enabled: true,
    audio_stream: 0,
    props: {
      volume_db: { type: "static", value: 0 },
      opacity: { type: "static", value: 1 },
      transform: {
        position: { type: "static", value: { x: 0, y: 0 } },
        scale: { type: "static", value: 1 },
        rotation: { type: "static", value: 0 },
      },
    },
  };
}

function track(id: string, kind: "video" | "audio", clips: Clip[] = [], locked = false): Track {
  return { id, kind, name: id, muted: false, solo: false, locked, clips };
}

function project(tracks: Track[], info: MediaInfo): Project {
  return {
    id: "p",
    format_version: 1,
    settings: {
      width: 1920,
      height: 1080,
      fps: { num: 30, den: 1 },
      sample_rate: 48000,
      still_image_duration: s(5),
    },
    media: [{ id: "media", path: "/a.mp4", fingerprint: "f", info }],
    sequences: [
      {
        id: "seq",
        name: "S",
        width: 1920,
        height: 1080,
        fps: { num: 30, den: 1 },
        sample_rate: 48000,
        auto_settings: true,
        tracks,
        markers: [],
      },
    ],
    active_sequence: "seq",
  };
}

const video = (streams: number): MediaInfo => ({
  kind: "video",
  duration: s(10),
  width: 1920,
  height: 1080,
  fps: { num: 30, den: 1 },
  audio_streams: streams,
});

function ids() {
  let n = 0;
  return () => {
    n += 1;
    return `id${n}`;
  };
}

describe("placement d'un média", () => {
  it("pose une vidéo sur la première piste vidéo", () => {
    const p = project([track("v1", "video"), track("a1", "audio")], video(1));
    const cmds = placeMediaCommands(p, "media", 0, "free", ids());
    expect(cmds).toEqual([
      {
        type: "AddClip",
        id: "id1",
        media: "media",
        track: "v1",
        at: 0,
        source_in: null,
        duration: null,
        mode: "free",
      },
    ]);
  });

  it("crée les pistes audio manquantes dans la même transaction", () => {
    const p = project([track("v1", "video"), track("a1", "audio")], video(2));
    const cmds = placeMediaCommands(p, "media", 0, "free", ids());
    expect(cmds.map((c) => c.type)).toEqual(["AddTrack", "AddClip"]);
  });

  it("une piste audio occupée ne compte pas en placement libre, mais compte en écrasement", () => {
    const p = project([track("v1", "video"), track("a1", "audio", [clip("x", 0, 20)])], video(1));
    expect(placeMediaCommands(p, "media", 0, "free", ids()).map((c) => c.type)).toEqual([
      "AddTrack",
      "AddClip",
    ]);
    expect(placeMediaCommands(p, "media", 0, "overwrite", ids()).map((c) => c.type)).toEqual([
      "AddClip",
    ]);
  });

  it("une piste verrouillée n'est jamais choisie", () => {
    const p = project([track("v1", "video", [], true), track("v2", "video")], video(0));
    const add = placeMediaCommands(p, "media", 0, "free", ids()).at(-1);
    expect(add?.type === "AddClip" && add.track).toBe("v2");
  });

  it("un média pas encore analysé ne produit rien", () => {
    const p = project([track("v1", "video")], video(0));
    p.media = [{ id: "media", path: "/a.mp4", fingerprint: "f", info: null }];
    expect(placeMediaCommands(p, "media", 0, "free", ids())).toEqual([]);
  });

  it("un seul représentant par groupe de clips liés", () => {
    const p = project(
      [
        track("v1", "video", [clip("v", 0, 5, "L")]),
        track("a1", "audio", [clip("a", 0, 5, "L"), clip("b", 6, 1)]),
      ],
      video(1),
    );
    const sequence = p.sequences[0];
    expect(sequence && onePerLinkGroup(sequence, ["v", "a", "b"])).toEqual(["v", "b"]);
  });
});
