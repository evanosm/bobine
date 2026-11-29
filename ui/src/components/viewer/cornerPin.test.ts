import { describe, expect, it } from "vitest";
import type { Clip, ClipEffect } from "../../bindings";
import type { Space } from "../../project/masks";
import {
  CORNER_NAMES,
  cornerOffsets,
  cornerPinCommands,
  cornerPoints,
  dragCorner,
} from "./cornerPin";

const BASE = { width: 1920, height: 1080 };

/** Un calque à demi taille (`fit` 0,5 : image 1920 × 1080 dans une séquence 960 × 540), tourné de 90° et déplacé. */
const space: Space = {
  toScreen: (p) => ({ x: 400 - p.y, y: 300 + p.x }),
  fromScreen: (p) => ({ x: p.y - 300, y: 400 - p.x }),
};

const effect = (params: ClipEffect["params"]): ClipEffect => ({
  id: "pin",
  kind: "corner_pin",
  enabled: true,
  seed: 0,
  params,
  options: {},
});

const clip = { id: "c1" } as Clip;

describe("poignées de l'effet coins", () => {
  it("lit huit déplacements, 0 quand un réglage manque", () => {
    const e = effect({ tr_x: { type: "static", value: -40 } });
    expect(cornerOffsets(e, 0)).toEqual([0, 0, -40, 0, 0, 0, 0, 0]);
  });

  it("interpole un coin animé entre ses keyframes", () => {
    const e = effect({
      bl_y: {
        type: "keyframed",
        value: [
          { time: 0, value: 0, easing: { type: "linear" } },
          { time: 100, value: -80, easing: { type: "linear" } },
        ],
      } as ClipEffect["params"][string],
    });
    expect(cornerOffsets(e, 50)[7]).toBeCloseTo(-40);
  });

  it("pose les coins au repos sur les quatre coins de l'image, en pixels de séquence", () => {
    const points = cornerPoints(BASE, 0.5, new Array(8).fill(0));
    expect(points).toEqual([
      { x: -480, y: -270 },
      { x: 480, y: -270 },
      { x: 480, y: 270 },
      { x: -480, y: 270 },
    ]);
  });

  it("un pixel de source vaut `fit` pixels de séquence", () => {
    const offsets = [0, 0, 0, 0, 0, 0, 100, -60];
    expect(cornerPoints(BASE, 0.5, offsets)[3]).toEqual({ x: -480 + 50, y: 270 - 30 });
  });

  it("glisser un coin à l'écran donne le déplacement en pixels de source, à travers la transformation du clip", () => {
    // Haut-gauche au repos : calque (-480, -270) -> écran (400 + 270, 300 - 480) = (670, -180).
    // On l'amène à l'écran (650, -150) : calque x = -150 - 300 = ... via fromScreen.
    const target = { x: 650, y: -150 };
    const next = dragCorner(space, BASE, 0.5, new Array(8).fill(0), 0, target);
    const layer = space.fromScreen(target);
    expect(next[0]).toBeCloseTo((layer.x + 480) / 0.5, 1);
    expect(next[1]).toBeCloseTo((layer.y + 270) / 0.5, 1);
    // Les trois autres coins ne bougent pas.
    expect(next.slice(2)).toEqual(new Array(6).fill(0));
  });

  it("ramener le coin sur sa place d'origine remet son déplacement à zéro", () => {
    const rest = space.toScreen({ x: 480, y: 270 });
    const next = dragCorner(space, BASE, 0.5, [0, 0, 0, 0, 30, 30, 0, 0], 2, rest);
    expect(next[4]).toBeCloseTo(0);
    expect(next[5]).toBeCloseTo(0);
  });

  it("borne le déplacement à ±16384", () => {
    const far = { x: 1e9, y: -1e9 };
    const next = dragCorner(space, BASE, 1, new Array(8).fill(0), 1, far);
    expect(Math.abs(next[2] ?? 0)).toBe(16384);
    expect(Math.abs(next[3] ?? 0)).toBe(16384);
  });

  it("n'envoie que les réglages qui changent : keyframe si animé, valeur fixe sinon", () => {
    const e = effect({
      tl_x: {
        type: "keyframed",
        value: [{ time: 0, value: 0, easing: { type: "linear" } }],
      } as ClipEffect["params"][string],
      tl_y: { type: "static", value: 0 },
    });
    const start = new Array(8).fill(0);
    const next = [12, -4, 0, 0, 0, 0, 0, 0];
    expect(cornerPinCommands(clip, e, 500, start, next)).toEqual([
      {
        type: "SetKeyframe",
        clip: "c1",
        prop: { effect: { effect: "pin", param: "tl_x" } },
        time: 500,
        value: 12,
        easing: null,
      },
      {
        type: "SetClipProp",
        clip: "c1",
        prop: { effect: { effect: "pin", param: "tl_y" } },
        value: -4,
      },
    ]);
    expect(cornerPinCommands(clip, e, 500, start, start)).toEqual([]);
  });

  it("nomme les coins dans l'ordre du Rust", () => {
    expect(CORNER_NAMES).toEqual(["tl", "tr", "br", "bl"]);
  });
});
