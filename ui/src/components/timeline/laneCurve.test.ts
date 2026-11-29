import { beforeEach, describe, expect, it } from "vitest";
import type { Clip } from "../../bindings";
import { laneClip, laneCurveStore, toggleLaneCurve } from "./laneCurve";

const keyed = { type: "keyframed", value: [{ time: 0, value: 1, easing: { type: "linear" } }] };
const still = { type: "static", value: 1 };

function clip(id: string, opacityAnimated: boolean): Clip {
  return {
    id,
    source: { type: "media", id: "m" },
    duration: 1000,
    props: {
      opacity: opacityAnimated ? keyed : still,
      volume_db: { type: "static", value: 0 },
      transform: {
        position: { type: "static", value: { x: 0, y: 0 } },
        scale: still,
        scale_xy: { type: "static", value: { x: 1, y: 1 } },
        rotation: { type: "static", value: 0 },
        anchor: { x: 0, y: 0 },
      },
      effects: [],
      masks: [],
      behaviors: [],
    },
  } as unknown as Clip;
}

describe("courbe d'une ligne de keyframes", () => {
  beforeEach(() => laneCurveStore.set(null));

  it("vise le clip choisi qui anime la propriété, sinon le premier qui l'anime", () => {
    const clips = [clip("a", false), clip("b", true), clip("c", true)];
    expect(laneClip(clips, "opacity", ["c"])?.id).toBe("c");
    expect(laneClip(clips, "opacity", ["a"])?.id).toBe("b");
    expect(laneClip([clip("a", false)], "opacity", [])).toBeNull();
  });

  it("se referme quand on rouvre la même ligne et garde la vue choisie pour la suivante", () => {
    toggleLaneCurve("b", "opacity");
    expect(laneCurveStore.get()).toMatchObject({ clip: "b", mode: "value" });
    laneCurveStore.set({ clip: "b", prop: "opacity", mode: "speed" });
    toggleLaneCurve("c", "opacity");
    expect(laneCurveStore.get()).toMatchObject({ clip: "c", mode: "speed" });
    toggleLaneCurve("c", "opacity");
    expect(laneCurveStore.get()).toBeNull();
  });
});
