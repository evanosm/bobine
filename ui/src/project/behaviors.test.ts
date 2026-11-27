import { describe, expect, it } from "vitest";
import type { Behavior, BehaviorKind, Clip } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import { behaviorMotionAt, NO_MOTION, seedFromId } from "./behaviors";
import { clip as mediaClip } from "./fixtures.test-utils";

const S = FLICKS_PER_SECOND;
const ms = (n: number) => Math.round((n * S) / 1000);

function behavior(kind: BehaviorKind, params: Record<string, number>): Behavior {
  return {
    id: "b1",
    kind,
    enabled: true,
    seed: 7,
    params: Object.fromEntries(
      Object.entries(params).map(([k, v]) => [k, { type: "static", value: v }]),
    ),
  };
}

function clipWith(behaviors: Behavior[]): Clip {
  const c = mediaClip("c", "m", 0, 10);
  return { ...c, source: { type: "null" }, props: { ...c.props, behaviors } };
}

function expectMotion(c: Clip, at: number, want: [number, number, number, number]) {
  const m = behaviorMotionAt(c, ms(at));
  const got = [m.dx, m.dy, m.rotation, m.scale];
  got.forEach((g, i) => {
    expect(Math.abs(g - (want[i] ?? 0))).toBeLessThan(1e-3);
  });
}

describe("comportements (miroir de behaviors.rs)", () => {
  // Mêmes nombres que `behaviors_give_the_reference_values_shared_with_the_viewer_overlay`.
  it("donne les valeurs de référence partagées avec le rendu Rust", () => {
    expectMotion(clipWith([behavior("float", { rotation: 8 })]), 500, [0, 8.836615, -3.217138, 1]);
    expectMotion(
      clipWith([behavior("wiggle", { amplitude: 30, rotation: 10, scale: 20 })]),
      1300,
      [-10.577049, -14.038106, -1.5533704, 1.072471],
    );
    const over = clipWith([behavior("overshoot", { amount: 1 })]);
    over.props.transform.position = {
      type: "keyframed",
      value: [
        { time: 0, value: { x: 0, y: 0 }, easing: { type: "linear" } },
        { time: S, value: { x: 300, y: 0 }, easing: { type: "linear" } },
      ],
    };
    expectMotion(over, 1100, [8.307106, 0, 0, 1]);
    expect(behaviorMotionAt(clipWith([behavior("spin", { speed: 45 })]), 2 * S).rotation).toBe(90);
  });

  it("un comportement désactivé ne bouge rien", () => {
    const b = { ...behavior("spin", {}), enabled: false };
    expect(behaviorMotionAt(clipWith([b]), 2 * S)).toEqual(NO_MOTION);
  });

  it("un paramètre absent prend sa valeur par défaut", () => {
    expect(behaviorMotionAt(clipWith([behavior("spin", {})]), S).rotation).toBe(90);
  });

  it("tire la même graine que Rust d'un id", () => {
    // FNV-1a 32 bits de "" et de "a" (valeurs connues).
    expect(seedFromId("")).toBe(0x811c9dc5);
    expect(seedFromId("a")).toBe(0xe40c292c);
  });
});
