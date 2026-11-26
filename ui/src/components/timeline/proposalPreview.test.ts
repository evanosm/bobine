import { describe, expect, it } from "vitest";
import type { Clip, Project, Sequence, Track } from "../../bindings";
import { FLICKS_PER_SECOND } from "../../time";
import { plannedFromCommands, removedSeconds } from "./proposalPreview";

const s = (seconds: number) => seconds * FLICKS_PER_SECOND;

function clip(id: string, start: number, duration: number): Clip {
  return {
    id,
    source: { type: "media", id: "m" },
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

function track(id: string, clips: Clip[]): Track {
  return { id, kind: "video", name: id, muted: false, solo: false, locked: false, clips };
}

const sequence: Sequence = {
  id: "s",
  name: "S",
  width: 1920,
  height: 1080,
  fps: { num: 30, den: 1 },
  sample_rate: 48000,
  auto_settings: false,
  tracks: [track("v1", [clip("a", 0, 4)]), track("v2", [])],
  markers: [],
};

const project = {
  media: [{ id: "m", path: "m.mp4", info: { kind: "video", duration: s(10) } }],
  settings: { still_image_duration: s(5) },
} as unknown as Project;

describe("aperçu d'une proposition sur la timeline", () => {
  it("un clip ajouté tombe à sa place, sur sa piste, avec le reste du média", () => {
    const { planned } = plannedFromCommands(
      [{ type: "AddClip", id: "n", media: "m", track: "v2", at: s(2), source_in: s(3) }],
      sequence,
      project,
    );
    expect(planned).toEqual([{ trackId: "v2", start: 2, end: 9 }]);
  });

  it("un clip déplacé garde sa durée et sa piste si aucune n'est donnée", () => {
    const { planned } = plannedFromCommands(
      [{ type: "MoveClip", clip: "a", at: s(6) }],
      sequence,
      project,
    );
    expect(planned).toEqual([{ trackId: "v1", start: 6, end: 10 }]);
  });

  it("une coupe prévue est un trait sur la piste du clip scindé", () => {
    const { splits } = plannedFromCommands(
      [{ type: "SplitClip", clip: "a", at: s(1.5), new_id: "b" }],
      sequence,
      project,
    );
    expect(splits).toEqual([{ trackId: "v1", at: 1.5 }]);
  });

  it("le temps gagné compte une seule fois les zones qui se chevauchent", () => {
    expect(
      removedSeconds([
        { start: 4, end: 6 },
        { start: 1, end: 2 },
        { start: 5, end: 7 },
      ]),
    ).toBe(4);
  });
});
