import { describe, expect, it } from "vitest";
import type { Clip, ClipValues } from "../../bindings";
import { FLICKS_PER_SECOND } from "../../time";
import {
  boundsOf,
  channelsOf,
  clampKeyTime,
  easingFromHandle,
  type GraphKey,
  handlesOf,
  moveKeyCommands,
  valueAt,
} from "./graphModel";
import { transformKeyCommands } from "./transformKeys";

const S = FLICKS_PER_SECOND;
const frame = S / 30;

function clip(): Clip {
  return {
    id: "c",
    timeline_start: 0,
    duration: 4 * S,
    source: { type: "media", id: "m" },
    props: {
      opacity: { type: "static", value: 1 },
      transform: {
        position: {
          type: "keyframed",
          value: [
            { time: 0, value: { x: 0, y: 10 }, easing: { type: "linear" } },
            { time: 2 * S, value: { x: 100, y: 10 }, easing: { type: "linear" } },
          ],
        },
        scale: {
          type: "keyframed",
          value: [
            { time: 0, value: 1, easing: { type: "ease_in_out" } },
            { time: S, value: 2, easing: { type: "linear" } },
          ],
        },
        rotation: { type: "static", value: 0 },
      },
    },
  } as unknown as Clip;
}

const keys: GraphKey[] = [
  { time: 0, value: 0, easing: { type: "linear" } },
  { time: S, value: 10, easing: { type: "hold" } },
  { time: 2 * S, value: 20, easing: { type: "linear" } },
];

describe("éditeur valeur / temps", () => {
  it("une propriété à deux valeurs donne deux courbes, X puis Y", () => {
    const channels = channelsOf(clip(), "position");
    expect(channels.map((c) => c.axis)).toEqual(["x", "y"]);
    expect(channels[0]?.keys.map((k) => k.value)).toEqual([0, 100]);
  });

  it("la valeur suit l'easing et un maintien garde la valeur jusqu'à la keyframe suivante", () => {
    expect(valueAt(keys, S / 2)).toBeCloseTo(5);
    expect(valueAt(keys, 1.5 * S)).toBe(10);
    expect(valueAt(keys, 5 * S)).toBe(20);
  });

  it("le cadre contient les courbes avec une marge en valeur", () => {
    const b = boundsOf(channelsOf(clip(), "scale"), 4 * S, S);
    expect(b.v0).toBeLessThan(1);
    expect(b.v1).toBeGreaterThan(2);
  });

  it("une keyframe glissée reste entre ses voisines, alignée sur une image", () => {
    expect(clampKeyTime(keys, 1, 3 * S, frame, 4 * S)).toBe(2 * S - frame);
    expect(clampKeyTime(keys, 1, -S, frame, 4 * S)).toBe(frame);
    expect(clampKeyTime(keys, 0, -S, frame, 4 * S)).toBe(0);
  });

  it("une poignée reposée à sa place redonne la même courbe", () => {
    const a: GraphKey = { time: 0, value: 1, easing: { type: "ease_in_out" } };
    const b: GraphKey = { time: S, value: 3, easing: { type: "linear" } };
    const h = handlesOf(a, b);
    expect(h).not.toBeNull();
    if (!h) return;
    expect(easingFromHandle(a, b, 1, h.p1[0], h.p1[1])).toEqual({
      type: "bezier",
      x1: 0.42,
      y1: 0,
      x2: 0.58,
      y2: 1,
    });
  });

  it("pas de poignée sur un maintien ni quand la valeur ne change pas", () => {
    expect(handlesOf(keys[1] as GraphKey, keys[2] as GraphKey)).toBeNull();
    const flat: GraphKey = { time: S, value: 0, easing: { type: "linear" } };
    expect(handlesOf(keys[0] as GraphKey, flat)).toBeNull();
  });

  it("déplacer une keyframe la décale puis change sa valeur, en gardant sa courbe", () => {
    const c = clip();
    const key = channelsOf(c, "position")[1]?.keys[1] as GraphKey;
    const list = moveKeyCommands(c, "position", "y", key, S, 50);
    expect(list[0]).toMatchObject({ type: "MoveKeyframes", delta: -S });
    expect(list[1]).toMatchObject({
      type: "SetKeyframe",
      time: S,
      value: { x: 100, y: 50 },
      easing: null,
    });
  });
});

describe("keyframe sur toute la transformation", () => {
  const values = {
    position: { x: 5, y: 6 },
    scale: 1.5,
    rotation: 10,
    opacity: 0.5,
    scale_xy: { x: 1, y: 1 },
  } as unknown as ClipValues;

  it("pose position, échelle, rotation et opacité avec la valeur du moment", () => {
    const list = transformKeyCommands(clip(), values, S / 2, frame / 2);
    expect(list.map((c) => (c.type === "SetKeyframe" ? c.prop : null))).toEqual([
      "position",
      "scale",
      "rotation",
      "opacity",
    ]);
    expect(list[1]).toMatchObject({ value: 1.5 });
  });

  it("un keyframe déjà là garde sa courbe (easing null)", () => {
    const list = transformKeyCommands(clip(), values, S, frame / 2);
    const scale = list.find((c) => c.type === "SetKeyframe" && c.prop === "scale");
    expect(scale).toMatchObject({ easing: null });
  });
});
