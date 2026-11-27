import { describe, expect, it } from "vitest";
import type { Clip, Sequence } from "../bindings";
import { activeCamera, blendViews, cameraFrame, layerFrame } from "./camera";
import { applyFrame } from "./parenting";

const view = { position: { x: 120, y: -40 }, zoom: 1.5, rotation: 10 };

function clip(id: string, source: Clip["source"], extra: Partial<Clip["props"]> = {}): Clip {
  return {
    id,
    source,
    source_in: 0,
    timeline_start: 0,
    duration: 1000,
    enabled: true,
    props: {
      transform: {
        position: { type: "static", value: { x: 0, y: 0 } },
        scale: { type: "static", value: 1 },
        rotation: { type: "static", value: 0 },
      },
      opacity: { type: "static", value: 1 },
      ...extra,
    },
  } as unknown as Clip;
}

function sequence(tracks: { clips: Clip[]; muted?: boolean }[]): Sequence {
  return {
    width: 1920,
    height: 1080,
    tracks: tracks.map((t, i) => ({
      id: `t${i}`,
      kind: "video",
      muted: false,
      transitions: [],
      ...t,
    })),
  } as unknown as Sequence;
}

describe("caméra 2D (même formule que crates/core/src/camera.rs)", () => {
  // Valeurs de référence COMMUNES avec `layer_frame_matches_the_viewer_reference_values`.
  it.each([
    [0, { x: 141.6194, y: 112.1113 }, 1.5],
    [1, { x: 183.7466, y: 54.6552 }, 1.2247],
    [-0.5, { x: -37.8406, y: 303.6846 }, 2.25],
  ])("voit le point (200, 50) à la profondeur %s comme le rendu", (depth, expected, scale) => {
    const frame = layerFrame(view, { screenFixed: false, depth });
    const seen = applyFrame(frame, { x: 200, y: 50 });
    expect(seen.x).toBeCloseTo(expected.x, 2);
    expect(seen.y).toBeCloseTo(expected.y, 2);
    expect(frame.scale).toBeCloseTo(scale, 3);
    expect(frame.rotation).toBeCloseTo(-10, 4);
  });

  it("laisse un calque fixé à l'écran en place", () => {
    expect(layerFrame(view, { screenFixed: true, depth: 0 }).scale).toBe(1);
  });

  it("ne cadre que les pistes sous la sienne, jamais un calque d'effets", () => {
    const camera = clip("cam", { type: "camera" } as Clip["source"]);
    camera.props.transform.scale = { type: "static", value: 2 };
    const above = clip("title", { type: "media", id: "m" });
    const below = clip("video", { type: "media", id: "m" });
    const fx = clip("fx", { type: "adjustment" } as Clip["source"]);
    const seq = sequence([{ clips: [above] }, { clips: [camera] }, { clips: [below] }]);
    const active = activeCamera(seq, 10);
    expect(active?.track).toBe(1);
    expect(cameraFrame(active, 0, above).scale).toBe(1);
    expect(cameraFrame(active, 2, below).scale).toBe(2);
    expect(cameraFrame(active, 2, fx).scale).toBe(1);
  });

  // Valeurs de référence COMMUNES avec `blend_views_matches_the_viewer_reference_values`.
  it("passe d'un cadre à l'autre comme le rendu (zoom sur une échelle log)", () => {
    const b = { position: { x: -60, y: 80 }, zoom: 6, rotation: -20 };
    const v = blendViews(view, b, 0.3);
    expect(v.position.x).toBeCloseTo(66, 4);
    expect(v.position.y).toBeCloseTo(-4, 4);
    expect(v.zoom).toBeCloseTo(2.273575, 4);
    expect(v.rotation).toBeCloseTo(1, 4);
  });

  it("anime le cadre sur une transition posée entre deux caméras", () => {
    const a = clip("a", { type: "camera" } as Clip["source"]);
    const b = clip(
      "b",
      { type: "camera" } as Clip["source"],
      {
        transform: {
          position: { type: "static", value: { x: 300, y: 0 } },
          scale: { type: "static", value: 4 },
          rotation: { type: "static", value: 0 },
        },
      } as Partial<Clip["props"]>,
    );
    b.timeline_start = 1000;
    const seq = sequence([{ clips: [a, b] }]);
    (seq.tracks[0] as { transitions: unknown[] }).transitions = [
      {
        id: "t",
        from: "a",
        to: "b",
        kind: "crossfade",
        duration: 400,
        direction: "left",
        easing: { type: "linear" },
      },
    ];
    const mid = activeCamera(seq, 1000);
    expect(mid?.clip.id).toBe("b");
    expect(mid?.view.position.x).toBeCloseTo(150, 4);
    expect(mid?.view.zoom).toBeCloseTo(2, 4);
    expect(activeCamera(seq, 799)?.clip.id).toBe("a");
    expect(activeCamera(seq, 799)?.view.zoom).toBeCloseTo(1, 1);
  });

  it("lit les comportements d'une caméra, comme le rendu", () => {
    const camera = clip(
      "cam",
      { type: "camera" } as Clip["source"],
      {
        behaviors: [
          {
            kind: "spin",
            enabled: true,
            seed: 1,
            params: { speed: { type: "static", value: 90 } },
          },
        ],
      } as unknown as Partial<Clip["props"]>,
    );
    camera.duration = 10 * 705600000;
    const found = activeCamera(sequence([{ clips: [camera] }]), 705600000);
    expect(found?.view.rotation).toBeCloseTo(90, 3);
  });

  it("ignore une caméra désactivée ou sur une piste masquée", () => {
    const camera = clip("cam", { type: "camera" } as Clip["source"]);
    expect(activeCamera(sequence([{ clips: [camera], muted: true }]), 10)).toBeNull();
    camera.enabled = false;
    expect(activeCamera(sequence([{ clips: [camera] }]), 10)).toBeNull();
  });
});
