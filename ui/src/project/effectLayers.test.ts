import { describe, expect, it } from "vitest";
import type { Clip, ClipEffect, Project, Track } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import { addEffectLayerCommands, trackTileCommands } from "./effectLayers";
import {
  duplicateCommands,
  moveEffectCommand,
  presetCommand,
  setEffectCommand,
} from "./effectStack";
import { EFFECT_TILES, LOOK_TILES } from "./effects";

const second = FLICKS_PER_SECOND;

function clip(id: string, start: number, duration: number): Clip {
  return {
    id,
    source: { type: "media", id: "m" },
    timeline_start: start * second,
    duration: duration * second,
    props: {},
  } as unknown as Clip;
}

function track(id: string, clips: Clip[], extra: Partial<Track> = {}): Track {
  return {
    id,
    kind: "video",
    name: id,
    muted: false,
    locked: false,
    clips,
    transitions: [],
    ...extra,
  } as unknown as Track;
}

function project(tracks: Track[]): Project {
  return {
    active_sequence: "s",
    sequences: [{ id: "s", fps: { num: 25, den: 1 }, tracks }],
    settings: { still_image_duration: 5 * second },
  } as unknown as Project;
}

const tile = (kind: string) => {
  const found = [...EFFECT_TILES, ...LOOK_TILES].find((t) => t.kind === kind);
  if (!found) throw new Error(`vignette ${kind} absente`);
  return found;
};

describe("ajouter un calque d'effets", () => {
  it("couvre la sélection et se pose sur la piste libre juste au-dessus", () => {
    // v1 (haut, libre), v2 (libre), v3 (le clip choisi).
    const p = project([track("v1", []), track("v2", []), track("v3", [clip("c", 2, 3)])]);
    const made = addEffectLayerCommands(p, ["c"], 0, "fx");
    expect(made?.commands).toEqual([
      {
        type: "AddAdjustmentLayer",
        id: "fx",
        track: "v2",
        at: 2 * second,
        duration: 3 * second,
        mode: null,
      },
    ]);
  });

  it("crée une piste juste au-dessus quand aucune n'est libre", () => {
    const p = project([track("v1", [clip("t", 0, 10)]), track("v2", [clip("c", 2, 3)])]);
    const made = addEffectLayerCommands(p, ["c"], 0, "fx");
    const [add, layer] = made?.commands ?? [];
    expect(add).toMatchObject({ type: "AddTrack", kind: "video", index: 1 });
    expect(layer).toMatchObject({ type: "AddAdjustmentLayer", at: 2 * second });
  });

  it("sans sélection, se pose à la tête de lecture au-dessus de tout ce qui est à l'image", () => {
    const p = project([
      track("v1", []),
      track("v2", [clip("a", 0, 10)]),
      track("v3", [clip("b", 0, 10)]),
    ]);
    const made = addEffectLayerCommands(p, [], 1, "fx");
    expect(made?.commands).toEqual([
      {
        type: "AddAdjustmentLayer",
        id: "fx",
        track: "v1",
        at: 1 * second,
        duration: 5 * second,
        mode: null,
      },
    ]);
  });

  it("une piste verrouillée ou masquée n'est jamais choisie", () => {
    const p = project([
      track("v1", [], { locked: true }),
      track("v2", [], { muted: true }),
      track("v3", [clip("c", 0, 2)]),
    ]);
    const [add] = addEffectLayerCommands(p, ["c"], 0, "fx")?.commands ?? [];
    expect(add).toMatchObject({ type: "AddTrack", index: 2 });
  });
});

describe("effets de piste", () => {
  it("une vignette posée sur une piste vidéo ajoute un effet de piste avec son préréglage", () => {
    expect(trackTileCommands(tile("filter"), track("v1", []), "e")).toEqual([
      {
        type: "AddTrackEffect",
        track: "v1",
        effect: "e",
        kind: "filter",
        preset: "warm",
        index: null,
      },
    ]);
  });

  it("rien pour le zoom d'impact, une piste audio ou une piste verrouillée", () => {
    expect(trackTileCommands(tile("punch_in"), track("v1", []))).toEqual([]);
    expect(trackTileCommands(tile("vignette"), track("a1", [], { kind: "audio" }))).toEqual([]);
    expect(trackTileCommands(tile("vignette"), track("v1", [], { locked: true }))).toEqual([]);
  });

  it("la pile d'une piste passe par les commandes de piste", () => {
    const owner = { type: "track" as const, track: track("v1", []) };
    expect(moveEffectCommand(owner, "e", 2)).toEqual({
      type: "MoveTrackEffect",
      track: "v1",
      effect: "e",
      index: 2,
    });
    expect(setEffectCommand(owner, "e", { enabled: false })).toMatchObject({
      type: "SetTrackEffect",
      track: "v1",
      enabled: false,
      preset: null,
    });
    expect(presetCommand(owner, "e", "cinema")).toMatchObject({
      type: "SetTrackEffect",
      preset: "cinema",
    });
  });

  it("dupliquer un effet de piste recopie ses valeurs juste sous lui", () => {
    const effect = {
      id: "e",
      kind: "vignette",
      enabled: true,
      seed: 3,
      params: { amount: { type: "static", value: 0.4 } },
      options: {},
    } as unknown as ClipEffect;
    const owner = {
      type: "track" as const,
      track: track("v1", [], { effects: [effect] } as Partial<Track>),
    };
    const [add, set] = duplicateCommands(owner, effect, "copy");
    expect(add).toMatchObject({ type: "AddTrackEffect", effect: "copy", index: 1 });
    expect(set).toMatchObject({
      type: "SetTrackEffect",
      effect: "copy",
      params: { amount: 0.4 },
      enabled: true,
      seed: 3,
    });
  });
});
