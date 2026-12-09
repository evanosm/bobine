import { describe, expect, it } from "vitest";
import type { MediaAsset, MediaInfo } from "../../bindings";
import { derushStages, needsTranscript } from "./derush";

const asset = (id: string, info: Partial<MediaInfo> | null): MediaAsset =>
  ({
    id,
    path: `/rushes/${id}.mp4`,
    info: info ? { kind: "video", audio_streams: 1, ...info } : null,
  }) as unknown as MediaAsset;

describe("préparation du dérush", () => {
  const media = [
    asset("talk", {}),
    asset("done", {}),
    asset("mute", { audio_streams: 0 }),
    asset("photo", { kind: "image", audio_streams: 0 }),
    asset("song", { kind: "audio" }),
    asset("unprobed", null),
  ];

  it("transcrit d'abord les rushes avec du son et sans transcript prêt", () => {
    const ids = media.map((m) => m.id);
    const statuses = {
      done: { state: "ready" as const },
      song: { state: "failed" as const, message: "x" },
    };
    expect(needsTranscript(media, ids, statuses)).toEqual(["talk", "song"]);
  });

  it("ne transcrit que les rushes choisis", () => {
    expect(needsTranscript(media, ["done", "mute"], { done: { state: "ready" } })).toEqual([]);
  });

  it("montre l'étape de transcription en premier, seulement quand il y en a une", () => {
    expect(derushStages(false)).toEqual(["measure", "moments", "sort"]);
    expect(derushStages(true, true)).toEqual(["transcribe", "measure", "watch", "moments", "sort"]);
  });
});
