import { describe, expect, it } from "vitest";
import type { Clip, ClipValues } from "../../bindings";
import { FLICKS_PER_SECOND } from "../../time";
import {
  boundsOf,
  channelsOf,
  clampBlockDelta,
  clampKeyTime,
  easingFromHandle,
  easingFromSpeedHandle,
  edgeSpeed,
  type GraphKey,
  handlesOf,
  isContinuous,
  keysInRect,
  moveKeyCommands,
  type SpeedSegment,
  smoothCommands,
  smoothSegments,
  speedAt,
  speedHandles,
  speedSegments,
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
    const yKeys = channelsOf(c, "position")[1]?.keys ?? [];
    const list = moveKeyCommands(c, "position", "y", yKeys, [1], -S, 40);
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

describe("graphe de vitesse", () => {
  it("une position va en ligne droite : sa vitesse est la longueur du trajet par seconde", () => {
    const [seg] = speedSegments(clip(), "position");
    expect(seg?.rate).toBeCloseTo(50); // 100 px en 2 s
    expect(seg ? speedAt(seg, S) : 0).toBeCloseTo(50, 1);
  });

  it("une courbe douce part à l'arrêt et va plus vite au milieu", () => {
    const [seg] = speedSegments(clip(), "scale");
    expect(seg).toBeDefined();
    if (!seg) return;
    expect(speedAt(seg, 0)).toBeCloseTo(0, 1);
    expect(speedAt(seg, S / 2)).toBeGreaterThan(seg.rate);
  });

  it("une poignée d'influence reposée à sa place redonne la même courbe", () => {
    const seg = {
      a: 0,
      b: S,
      easing: { type: "bezier", x1: 0.3, y1: 0.6, x2: 0.7, y2: 1 } as const,
      rate: 2,
    };
    const h = speedHandles(seg);
    expect(h).not.toBeNull();
    if (!h) return;
    expect(easingFromSpeedHandle(seg, "out", h.out[0], h.out[1])).toEqual(seg.easing);
    expect(easingFromSpeedHandle(seg, "in", h.in[0], h.in[1])).toEqual(seg.easing);
  });

  it("tirer la poignée de sortie plus loin allonge l'influence sans toucher l'arrivée", () => {
    const seg = { a: 0, b: S, easing: { type: "ease_in_out" } as const, rate: 1 };
    const e = easingFromSpeedHandle(seg, "out", 0.8 * S, 0);
    expect(e).toEqual({ type: "bezier", x1: 0.8, y1: 0, x2: 0.58, y2: 1 });
  });

  it("une poignée ramenée sur sa keyframe garde une influence attrapable", () => {
    const seg = { a: 0, b: S, easing: { type: "linear" } as const, rate: 1 };
    const e = easingFromSpeedHandle(seg, "in", 2 * S, 1);
    expect(e.type === "bezier" && e.x2).toBeCloseTo(0.99, 3);
  });
});

describe("sélection multiple dans le graphe (0.6)", () => {
  const four: GraphKey[] = [
    { time: 0, value: 0, easing: { type: "linear" } },
    { time: S, value: 10, easing: { type: "linear" } },
    { time: 2 * S, value: 20, easing: { type: "linear" } },
    { time: 3 * S, value: 5, easing: { type: "linear" } },
  ];

  it("déplace plusieurs keyframes ensemble, en temps puis en valeur, en une transaction", () => {
    const c = clip();
    const scaleKeys = channelsOf(c, "scale")[0]?.keys ?? [];
    const list = moveKeyCommands(c, "scale", null, scaleKeys, [0, 1], frame * 3, 0.5);
    expect(list[0]).toMatchObject({
      type: "MoveKeyframes",
      keys: [
        { clip: "c", prop: "scale", time: 0 },
        { clip: "c", prop: "scale", time: S },
      ],
      delta: frame * 3,
    });
    expect(list.slice(1)).toMatchObject([
      { type: "SetKeyframe", time: frame * 3, value: 1.5, easing: null },
      { type: "SetKeyframe", time: S + frame * 3, value: 2.5, easing: null },
    ]);
  });

  it("un bloc s'arrête une image avant une keyframe non choisie et au bord du clip", () => {
    expect(clampBlockDelta(four, [1, 2], 2 * S, frame, 4 * S)).toBe(S - frame);
    expect(clampBlockDelta(four, [0, 1], -S, frame, 4 * S)).toBe(0);
    expect(clampBlockDelta(four, [2, 3], 5 * S, frame, 4 * S)).toBe(S);
  });

  it("le rectangle prend les keyframes de tous les axes qu'il contient", () => {
    const channels = [
      { axis: "x" as const, keys: four },
      { axis: "y" as const, keys: four.map((k) => ({ ...k, value: 100 })) },
    ];
    expect(keysInRect(channels, 0.5 * S, 2.5 * S, 0, 15)).toEqual([1]);
    expect(keysInRect(channels, 2.5 * S, 0.5 * S, 150, 0)).toEqual([1, 2]);
  });
});

describe("vitesse continue (0.6)", () => {
  // Une valeur qui monte de 0 à 10 en 1 s (doux), puis de 10 à 40 en 1 s (linéaire).
  const segments: SpeedSegment[] = [
    { a: 0, b: S, easing: { type: "ease_in_out" }, rate: 10 },
    { a: S, b: 2 * S, easing: { type: "linear" }, rate: 30 },
  ];

  it("lisser une keyframe donne la même vitesse des deux côtés, la moyenne des segments", () => {
    const [before, after] = smoothSegments(segments, [S]);
    if (!before || !after) throw new Error("segments");
    expect(edgeSpeed(before, "in")).toBeCloseTo(20, 1);
    expect(edgeSpeed(after, "out")).toBeCloseTo(20, 1);
    expect(isContinuous(before, after)).toBe(true);
    expect(isContinuous(segments[0] as SpeedSegment, segments[1] as SpeedSegment)).toBe(false);
  });

  it("lisser une keyframe de bout ne change rien ; sinon une transaction par segment changé", () => {
    const c = clip();
    expect(smoothCommands(c, "scale", segments, [0, 2 * S])).toEqual([]);
    const list = smoothCommands(c, "scale", segments, [S]);
    expect(list.map((cmd) => cmd.type === "SetKeyframeEasing" && cmd.keys[0]?.time)).toEqual([
      0,
      S,
    ]);
  });

  it("un sommet (monte puis redescend) se lisse à vitesse nulle", () => {
    const peak: SpeedSegment[] = [
      { a: 0, b: S, easing: { type: "linear" }, rate: 10 },
      { a: S, b: 2 * S, easing: { type: "linear" }, rate: -10 },
    ];
    const [before, after] = smoothSegments(peak, [S]);
    expect(before ? edgeSpeed(before, "in") : 1).toBeCloseTo(0, 3);
    expect(after ? edgeSpeed(after, "out") : 1).toBeCloseTo(0, 3);
  });
});
