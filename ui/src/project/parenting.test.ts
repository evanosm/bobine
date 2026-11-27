import { describe, expect, it } from "vitest";
import type { Animatable, Clip, Project, Sequence } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import {
  applyFrame,
  createNullCommands,
  parentCandidates,
  parentCommands,
  parentFrameAt,
  turnBack,
} from "./parenting";

const S = FLICKS_PER_SECOND;

function linear<T>(a: T, b: T): Animatable<T> {
  return {
    type: "keyframed",
    value: [
      { time: 0, value: a, easing: { type: "linear" } },
      { time: 2 * S, value: b, easing: { type: "linear" } },
    ],
  };
}

function clip(id: string, source: Clip["source"], parent: string | null = null): Clip {
  return {
    id,
    source,
    link: null,
    timeline_start: 0,
    source_in: 0,
    duration: 10 * S,
    enabled: true,
    audio_stream: 0,
    props: {
      volume_db: { type: "static", value: 0 },
      opacity: { type: "static", value: 1 },
      transform: {
        position: { type: "static", value: { x: 100, y: 0 } },
        scale: { type: "static", value: 1 },
        rotation: { type: "static", value: 0 },
      },
      parent,
    },
  };
}

/** Même scène que `crates/core/tests/parenting.rs` : mêmes valeurs de référence des deux côtés. */
function scene(): Sequence {
  const nul = clip("n", { type: "null" });
  nul.props.transform.position = linear({ x: 0, y: 0 }, { x: 300, y: 0 });
  nul.props.transform.rotation = linear(0, 90);
  const title = clip("title", { type: "media", id: "m" }, "n");
  const other = clip("other", { type: "media", id: "m" }, "title");
  return {
    id: "s",
    name: "S",
    width: 1920,
    height: 1080,
    fps: { num: 30, den: 1 },
    sample_rate: 48000,
    auto_settings: false,
    tracks: [
      {
        id: "v3",
        kind: "video",
        name: "V3",
        muted: false,
        solo: false,
        locked: false,
        volume_db: 0,
        pan: 0,
        clips: [nul],
        transitions: [],
      },
      {
        id: "v2",
        kind: "video",
        name: "V2",
        muted: false,
        solo: false,
        locked: false,
        volume_db: 0,
        pan: 0,
        clips: [title],
        transitions: [],
      },
      {
        id: "v1",
        kind: "video",
        name: "V1",
        muted: false,
        solo: false,
        locked: false,
        volume_db: 0,
        pan: 0,
        clips: [other],
        transitions: [],
      },
    ],
    markers: [],
    micro_fades: true,
  } as Sequence;
}

const at = (sequence: Sequence, id: string) =>
  sequence.tracks.flatMap((t) => t.clips).find((c) => c.id === id) as Clip;

describe("parenté (0.5)", () => {
  it("un enfant suit son nul animé à plusieurs instants, comme le rendu", () => {
    const sequence = scene();
    const title = at(sequence, "title");
    const world = (seconds: number) =>
      applyFrame(parentFrameAt(sequence, title, seconds * S), { x: 100, y: 0 });
    expect(world(0)).toEqual({ x: 100, y: 0 });
    const half = Math.SQRT1_2 * 100;
    expect(world(1).x).toBeCloseTo(150 + half, 3);
    expect(world(1).y).toBeCloseTo(half, 3);
    // Après la dernière keyframe : la dernière valeur.
    expect(world(5).x).toBeCloseTo(300, 3);
    expect(world(5).y).toBeCloseTo(100, 3);
  });

  it("un parent qui tourne par comportement fait tourner ses enfants, comme le rendu (0.6-B)", () => {
    const sequence = scene();
    const nul = at(sequence, "n");
    nul.props.transform.position = { type: "static", value: { x: 0, y: 0 } };
    nul.props.transform.rotation = { type: "static", value: 0 };
    nul.props.behaviors = [
      {
        id: "b2",
        kind: "spin",
        enabled: true,
        seed: 0,
        params: { speed: { type: "static", value: 90 } },
      },
    ];
    // Même valeur que `crates/core/tests/shapes_playback.rs` : 90 °/s pendant 3 s.
    expect(parentFrameAt(sequence, at(sequence, "title"), 3 * S).rotation).toBeCloseTo(270, 3);
  });

  it("un déplacement à l'écran est ramené dans le repère du parent", () => {
    const frame = { offset: { x: 50, y: 0 }, scale: 2, rotation: 90 };
    const back = turnBack(frame, { x: 0, y: 20 });
    expect(back.x).toBeCloseTo(10, 6);
    expect(back.y).toBeCloseTo(0, 6);
  });

  it("propose comme parent les nuls d'abord, jamais soi-même ni un descendant", () => {
    const sequence = scene();
    const ids = (c: string) => parentCandidates(sequence, at(sequence, c)).map((p) => p.id);
    expect(ids("other")).toEqual(["n", "title"]);
    // `other` descend de `title` : une boucle serait refusée.
    expect(ids("title")).toEqual(["n"]);
    expect(ids("n")).toEqual([]);
  });

  it("lier ou délier tient en une commande", () => {
    expect(parentCommands(["a"], "n", 30)).toEqual([
      { type: "SetParent", clips: ["a"], parent: "n", at: 30 },
    ]);
    expect(parentCommands(["a"], null, 30)).toEqual([{ type: "ClearParent", clips: ["a"] }]);
    expect(parentCommands([], "n", 0)).toEqual([]);
  });

  it("un nul de plugin : piste libre, keyframes puis liens, en une transaction", () => {
    const sequence = scene();
    const project = {
      settings: { still_image_duration: 5 * S },
      sequences: [sequence],
      active_sequence: "s",
    } as unknown as Project;
    const keys = [
      { prop: "position", offset: 0, value: { x: 0, y: 0 }, easing: { type: "linear" } },
    ] as const;
    const made = createNullCommands(
      project,
      { at: 20 * S, duration: S, keys: [...keys], children: ["title"], parentAt: null },
      "n2",
    );
    expect(made?.clip).toBe("n2");
    expect(made?.commands.map((c) => c.type)).toEqual(["AddNull", "PasteKeyframes", "SetParent"]);
    expect(made?.commands[0]).toMatchObject({ track: "v3", at: 20 * S, duration: S });
  });
});
