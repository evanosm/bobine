import { describe, expect, it } from "vitest";
import type { Clip } from "../../../bindings";
import { ease } from "../../../project/easings";
import { clip, project, s, track } from "../../../project/fixtures.test-utils";
import { FLICKS_PER_SECOND } from "../../../time";
import { layoutRows, RULER_HEIGHT } from "../../timeline/geometry";
import { pickTimeline, timelineRectOf } from "./timelinePick";
import { layerAt, numberAt, vecAt, viewerLayers } from "./viewerPick";

/**
 * Mode sélection (V2) : chaque type d'élément listé par le brief est pointable, et donne la
 * bonne référence typée. Timeline : 10 px par seconde, pistes de 60 (vidéo) et 36 px (audio).
 */
function timeline() {
  const animated: Clip = {
    ...clip("c1", "m", 10, 5),
    props: {
      ...clip("c1", "m", 10, 5).props,
      opacity: {
        type: "keyframed",
        value: [
          { time: 0, value: 0, easing: { type: "linear" } },
          { time: s(2), value: 1, easing: { type: "linear" } },
        ],
      },
    },
  };
  const p = project([track("v1", "video", [animated]), track("a1", "audio")]);
  const sequence = p.sequences[0] ?? null;
  if (sequence)
    sequence.markers = [
      {
        id: "mk",
        time: s(30),
        duration: 0,
        label: "",
        color: "blue",
        author: null,
        resolved: false,
      },
    ];
  const rows = layoutRows(sequence, {});
  return {
    sequence,
    rows,
    view: { pxPerSecond: 10, scrollX: 0, scrollY: 0 },
    width: 800,
    height: 200,
  };
}

const y = (rowTop: number) => RULER_HEIGHT + rowTop;

// Le cadre remplit exactement la zone (zoom 50 %, décalé de la marge haute de « Ajuster »).
const FILLS_AREA = { zoom: 0.5, pan: { x: 0, y: 24 } };

describe("pointer sur la timeline", () => {
  it("un clip", () => {
    const hit = pickTimeline(timeline(), 120, y(20));
    expect(hit?.ref).toEqual({ kind: "clip", clip: "c1" });
    expect(hit?.rect.x).toBe(100);
    expect(hit?.rect.width).toBe(50);
  });

  it("une piste, ailleurs sur sa ligne", () => {
    expect(pickTimeline(timeline(), 400, y(20))?.ref).toEqual({ kind: "track", track: "v1" });
    expect(pickTimeline(timeline(), 400, y(60))?.ref).toEqual({ kind: "track", track: "a1" });
  });

  it("un keyframe (losange en bas du clip)", () => {
    // Clip de V1 : y = 28 + 2, hauteur 55 → losange à y = 28 + 2 + 55 - 6 = 79.
    const hit = pickTimeline(timeline(), 120, 79);
    expect(hit?.ref).toEqual({ kind: "keyframe", clip: "c1", prop: "opacity", time: s(2) });
  });

  it("un marqueur sur la règle", () => {
    expect(pickTimeline(timeline(), 302, 10)?.ref).toEqual({ kind: "marker", marker: "mk" });
  });

  it("une plage de temps en glissant sur la règle", () => {
    const hit = pickTimeline(timeline(), 200, 10, 50);
    expect(hit?.ref).toEqual({ kind: "range", start: s(5), end: s(20) });
  });

  it("le survol d'une puce retrouve l'élément", () => {
    const rect = timelineRectOf(timeline(), { kind: "clip", clip: "c1" });
    expect(rect).toEqual({ x: 100, y: y(2), width: 50, height: 55 });
    expect(timelineRectOf(timeline(), { kind: "clip", clip: "absent" })).toBeNull();
  });
});

describe("pointer un calque dans le viewer", () => {
  // Séquence 1920×1080 affichée dans une zone de 960×540 : échelle 0,5.
  const area = { x: 0, y: 0, width: 960, height: 540 };

  it("le calque du dessus est choisi par test de position sur les rectangles de composition", () => {
    const small: Clip = {
      ...clip("pip", "m", 0, 10),
      props: {
        ...clip("pip", "m", 0, 10).props,
        transform: {
          position: { type: "static", value: { x: 480, y: 270 } },
          scale: { type: "static", value: 0.25 },
          rotation: { type: "static", value: 0 },
        },
      },
    };
    const p = project([
      track("v2", "video", [small]),
      track("v1", "video", [clip("full", "m", 0, 10)]),
    ]);
    const sequence = p.sequences[0];
    if (!sequence) throw new Error("séquence");
    const layers = viewerLayers(
      sequence,
      p.media,
      1,
      area,
      FLICKS_PER_SECOND,
      new Map(),
      FILLS_AREA,
    );
    // V2 (première piste) est au-dessus ; le PiP fait 480×270 px de séquence, centré à
    // (960 + 480, 540 + 270) → à l'écran (720, 405), 240×135.
    expect(layers.map((l) => l.clip.id)).toEqual(["pip", "full"]);
    expect(layers[0]?.rect).toEqual({ x: 600, y: 337.5, width: 240, height: 135 });
    expect(layerAt(layers, 700, 400)?.clip.id).toBe("pip");
    expect(layerAt(layers, 100, 100)?.clip.id).toBe("full");
  });

  it("un clip désactivé ou hors de la tête de lecture n'est pas pointable", () => {
    const off = { ...clip("off", "m", 0, 10), enabled: false };
    const later = clip("later", "m", 20, 5);
    const p = project([track("v1", "video", [off, later])]);
    const sequence = p.sequences[0];
    if (!sequence) throw new Error("séquence");
    expect(viewerLayers(sequence, p.media, 1, area, FLICKS_PER_SECOND)).toEqual([]);
  });
});

describe("calque animé dans le viewer", () => {
  it("suit l'easing des keyframes, comme le rendu : le rectangle ne décroche pas de l'image", () => {
    const easing = { type: "ease_out" } as const;
    const x = numberAt(
      {
        type: "keyframed",
        value: [
          { time: 0, value: 0, easing },
          { time: 1000, value: 100, easing: { type: "linear" } },
        ],
      },
      250,
    );
    expect(x).toBeCloseTo(100 * ease(easing, 0.25));
    expect(x).toBeGreaterThan(25);
    const p = vecAt(
      {
        type: "keyframed",
        value: [
          { time: 0, value: { x: 0, y: 0 }, easing: { type: "hold" } },
          { time: 1000, value: { x: 50, y: 50 }, easing: { type: "linear" } },
        ],
      },
      900,
    );
    expect(p).toEqual({ x: 0, y: 0 });
  });
});

describe("forme et comportements dans le viewer (0.6)", () => {
  it("une forme qui tourne a sa boîte à l'instant, tournée comme au rendu", () => {
    const area = { x: 0, y: 0, width: 960, height: 540 };
    const base = clip("sh", "m", 0, 10);
    const shape: Clip = {
      ...base,
      source: {
        type: "shape",
        geometry: { kind: "ellipse", size: { type: "static", value: { x: 400, y: 200 } } },
        fill: { type: "solid", color: "#E5484D" },
        stroke: null,
      },
      props: {
        ...base.props,
        behaviors: [{ id: "b1", kind: "spin", enabled: true, seed: 1, params: {} }],
      },
    };
    const p = project([track("v1", "video", [shape])]);
    const sequence = p.sequences[0];
    if (!sequence) throw new Error("séquence");
    // Rotation continue à 90 °/s par défaut : un quart de tour à 1 s.
    const [layer] = viewerLayers(
      sequence,
      p.media,
      1,
      area,
      FLICKS_PER_SECOND,
      new Map(),
      FILLS_AREA,
    );
    expect(layer?.box.rotation).toBeCloseTo(90);
    expect(layer?.base).toEqual({ width: 400, height: 200 });
    // Écran de 960 × 540 pour 1920 × 1080 : boîte 200 × 100 tournée, englobante 100 × 200.
    expect(layer?.rect.width).toBeCloseTo(100);
    expect(layer?.rect.height).toBeCloseTo(200);
  });
});
