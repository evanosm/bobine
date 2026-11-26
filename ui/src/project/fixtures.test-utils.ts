import type { Clip, MediaInfo, MediaRange, Project, Track } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";

/** Fixtures partagées par les tests V1 (compositions, dérush). */
export const s = (seconds: number) => Math.round(seconds * FLICKS_PER_SECOND);

export function clip(id: string, media: string, start: number, duration: number): Clip {
  return {
    id,
    source: { type: "media", id: media },
    link: null,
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

export function track(id: string, kind: "video" | "audio", clips: Clip[] = []): Track {
  return { id, kind, name: id, muted: false, solo: false, locked: false, clips };
}

export const VIDEO_INFO: MediaInfo = {
  kind: "video",
  duration: s(10),
  width: 1920,
  height: 1080,
  fps: { num: 25, den: 1 },
  audio_streams: 1,
};

export function project(
  tracks: Track[] = [track("v1", "video"), track("a1", "audio")],
  ranges: MediaRange[] = [],
): Project {
  return {
    id: "p",
    format_version: 2,
    settings: {
      width: 1920,
      height: 1080,
      fps: { num: 30, den: 1 },
      sample_rate: 48000,
      still_image_duration: s(5),
    },
    media: [{ id: "m", path: "C:/rush/interview.mp4", fingerprint: "f", info: VIDEO_INFO, ranges }],
    sequences: [
      {
        id: "seq",
        name: "Séquence 1",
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
