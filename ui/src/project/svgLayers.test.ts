import { describe, expect, it } from "vitest";
import type { Clip, Project } from "../bindings";
import { canDecomposeSvg } from "./svgLayers";

function clip(id: string, media: string, svgLayer: number | null = null): Clip {
  return {
    id,
    source: { type: "media", id: media },
    props: { svg_layer: svgLayer },
  } as unknown as Clip;
}

function project(layers: number): Project {
  return {
    active_sequence: "s",
    sequences: [
      {
        id: "s",
        tracks: [
          {
            id: "v1",
            kind: "video",
            clips: [clip("logo", "svg"), clip("part", "svg", 1), clip("photo", "png")],
          },
        ],
      },
    ],
    media: [
      { id: "svg", path: "/logo.svg", vector: { nodes: 10, group_depth: 2, layers } },
      { id: "png", path: "/photo.png" },
    ],
  } as unknown as Project;
}

describe("décomposer un SVG en calques (0.6-D)", () => {
  it("un SVG entier à plusieurs calques se décompose", () => {
    expect(canDecomposeSvg(project(3), "logo")).toBe(true);
  });

  it("ni un calque déjà séparé, ni une image fixe, ni un SVG d'un seul calque", () => {
    expect(canDecomposeSvg(project(3), "part")).toBe(false);
    expect(canDecomposeSvg(project(3), "photo")).toBe(false);
    expect(canDecomposeSvg(project(1), "logo")).toBe(false);
    // Plus de 256 calques : le sondage les note à 0, rien à séparer.
    expect(canDecomposeSvg(project(0), "logo")).toBe(false);
  });
});
