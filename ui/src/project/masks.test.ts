import { describe, expect, it } from "vitest";
import type { Clip, Mask } from "../bindings";
import { clip } from "./fixtures.test-utils";
import {
  MASK_MODES,
  maskBase,
  maskTarget,
  quickMaskPath,
  reshapeMaskCommands,
  setMaskPathCommand,
  takesMasks,
} from "./masks";
import { splitSegment } from "./pathEdit";
import { evaluatedPath } from "./shapes";

const square = {
  closed: true,
  points: [
    { position: { x: -10, y: -10 }, in_handle: { x: 0, y: 0 }, out_handle: { x: 0, y: 0 } },
    { position: { x: 10, y: -10 }, in_handle: { x: 0, y: 0 }, out_handle: { x: 0, y: 0 } },
    { position: { x: 10, y: 10 }, in_handle: { x: 0, y: 0 }, out_handle: { x: 0, y: 0 } },
  ],
};

describe("masques (miroir de masks.rs)", () => {
  it("un rectangle rapide fait les 3/5 du calque, fermé et centré", () => {
    const path = quickMaskPath("rectangle", { width: 1000, height: 500 });
    expect(path.closed).toBe(true);
    const xs = path.points.map((p) => p.position.x ?? 0);
    expect(Math.max(...xs)).toBe(300);
    expect(Math.min(...xs)).toBe(-300);
    expect(quickMaskPath("ellipse", { width: 100, height: 100 }).points).toHaveLength(4);
  });

  it("un calque d'effets a le cadre pour repère, un média son image ajustée au cadre", () => {
    const seq = { width: 1920, height: 1080 };
    const adjustment = { ...clip("a", "m", 0, 10), source: { type: "adjustment" } } as Clip;
    expect(maskBase(adjustment, seq, [], new Map())).toEqual({ width: 1920, height: 1080 });
    expect(takesMasks(adjustment)).toBe(true);
    const media = clip("c", "m", 0, 10);
    const base = maskBase(
      media,
      seq,
      [{ id: "m", info: { width: 3840, height: 2160 } }] as never,
      new Map(),
    );
    expect(base).toEqual({ width: 1920, height: 1080 });
  });

  it("un tracé animé reçoit une keyframe à l'instant, un tracé fixe est remplacé", () => {
    const fixed: Mask = { id: "m", path: { type: "static", value: square }, mode: "add" };
    const keyed: Mask = {
      id: "m",
      path: { type: "keyframed", value: [{ time: 0, value: square, easing: { type: "linear" } }] },
      mode: "add",
    };
    const path = evaluatedPath(square);
    expect(setMaskPathCommand("c", fixed, path, 42)).toMatchObject({ time: null });
    expect(setMaskPathCommand("c", keyed, path, 42)).toMatchObject({ time: 42 });
  });

  it("les sept modes d'After Effects, « aucun » en tête comme dans son menu", () => {
    expect(MASK_MODES).toEqual([
      "none",
      "add",
      "subtract",
      "intersect",
      "lighten",
      "darken",
      "difference",
    ]);
  });

  it("polygone et étoile rapides tiennent dans le petit côté du calque", () => {
    const star = quickMaskPath("star", { width: 1000, height: 500 });
    expect(star.points).toHaveLength(10);
    const ys = star.points.map((p) => p.position.y ?? 0);
    expect(Math.min(...ys)).toBeCloseTo(-150);
    expect(quickMaskPath("polygon", { width: 100, height: 100 }).points).toHaveLength(6);
  });

  it("les outils masquent le premier calque vidéo choisi qui prend des masques", () => {
    const a = clip("a", "m", 0, 10);
    const b = clip("b", "m", 0, 10);
    const sequence = {
      tracks: [
        { kind: "audio", clips: [{ ...a, id: "son" }] },
        { kind: "video", clips: [a, b] },
      ],
    } as never;
    expect(maskTarget(sequence, ["b"])?.id).toBe("b");
    expect(maskTarget(sequence, ["son"])).toBeNull();
    expect(maskTarget(sequence, [])).toBeNull();
  });

  it("un sommet ajouté à un masque animé passe dans toutes ses keyframes, en une transaction", () => {
    const keyed: Mask = {
      id: "m",
      path: {
        type: "keyframed",
        value: [
          { time: 0, value: square, easing: { type: "linear" } },
          { time: 50, value: square, easing: { type: "linear" } },
        ],
      },
      mode: "add",
    };
    const commands = reshapeMaskCommands("c", keyed, (p) => splitSegment(p, 0, 0.5));
    expect(commands).toHaveLength(3);
    expect(commands.map((c) => c.type)).toEqual(["SetMaskPath", "SetMaskPath", "SetMaskPath"]);
    expect(commands[0]).toMatchObject({ clip: "c", mask: "m", time: null });
  });
});
