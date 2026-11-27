import { describe, expect, it } from "vitest";
import type { Clip } from "../../bindings";
import { layerFrame } from "../../project/camera";
import { applyFrame, IDENTITY } from "../../project/parenting";
import { cameraCommands, panned, rolled, zoomed } from "./cameraGesture";

const NO_LINK = { screenFixed: false, depth: 0 };

describe("gestes sur le cadre de la caméra", () => {
  it.each([
    [1, 0],
    [2, 30],
    [0.5, -75],
  ])("un glissé emmène l'image avec la main (zoom %s, roulis %s°)", (zoom, rotation) => {
    const start = { position: { x: 40, y: -20 }, zoom, rotation };
    const delta = { x: 120, y: -45 };
    const world = { x: 300, y: 80 };
    const view = (p: { x: number; y: number }) => ({ position: p, zoom, rotation });
    const before = applyFrame(layerFrame(view(start.position), NO_LINK), world);
    const after = applyFrame(
      layerFrame(view(panned(start, { zoom, rotation }, IDENTITY, delta)), NO_LINK),
      world,
    );
    // Arrondi du point regardé au pixel : écart de moins d'un pixel × zoom.
    expect(Math.abs(after.x - before.x - delta.x)).toBeLessThan(zoom + 0.01);
    expect(Math.abs(after.y - before.y - delta.y)).toBeLessThan(zoom + 0.01);
  });

  it("rapproche quand un coin s'éloigne du centre, borné", () => {
    const center = { x: 0, y: 0 };
    expect(zoomed(1, center, { x: 100, y: 0 }, { x: 150, y: 0 })).toBe(1.5);
    expect(zoomed(90, center, { x: 10, y: 0 }, { x: 1000, y: 0 })).toBe(100);
  });

  it("fait tourner l'image avec la main, par 15° avec Maj", () => {
    expect(rolled(10, 25, false)).toBe(-15);
    expect(rolled(0, 22, true)).toBe(-15);
  });

  it("pose une keyframe sur une propriété animée, une valeur fixe sinon", () => {
    const clip = {
      id: "cam",
      props: {
        transform: {
          position: { type: "static", value: { x: 0, y: 0 } },
          scale: { type: "keyframed", value: [] },
          rotation: { type: "static", value: 0 },
        },
      },
    } as unknown as Clip;
    const start = { position: { x: 0, y: 0 }, zoom: 1, rotation: 0 };
    const list = cameraCommands(clip, 42, start, { ...start, position: { x: 5, y: 0 }, zoom: 2 });
    expect(list.map((c) => c.type)).toEqual(["SetClipProp", "SetKeyframe"]);
    expect(cameraCommands(clip, 42, start, start)).toEqual([]);
  });
});
