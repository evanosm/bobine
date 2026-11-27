import { describe, expect, it } from "vitest";
import type { ShapeSource } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import { clip, project, s, track } from "./fixtures.test-utils";
import {
  addShapeCommands,
  defaultShape,
  geometryPath,
  gradientAngle,
  makePaint,
  paintColor,
  paintEndColor,
  pathAt,
  shapeBounds,
  svgPath,
} from "./shapes";

const seq = project().sequences[0];
if (!seq) throw new Error("séquence de test");

describe("formes (miroir de shapes.rs)", () => {
  it("un rectangle a huit points et la boîte de sa taille, contour compris", () => {
    const shape: ShapeSource = {
      geometry: {
        kind: "rectangle",
        size: { type: "static", value: { x: 200, y: 100 } },
        corner_radius: { type: "static", value: 20 },
      },
      fill: null,
      stroke: {
        paint: { type: "solid", color: "#ffffff" },
        width: { type: "static", value: 10 },
        join: "miter",
        cap: "butt",
      },
    };
    expect(geometryPath(shape.geometry, 0).points).toHaveLength(8);
    expect(shapeBounds(shape, 0)).toEqual({ width: 210, height: 110 });
  });

  it("une étoile alterne rayon extérieur et intérieur, premier sommet en haut", () => {
    const path = geometryPath(
      {
        kind: "star",
        points: 5,
        radius: { type: "static", value: 100 },
        inner_radius: { type: "static", value: 40 },
      },
      0,
    );
    expect(path.points).toHaveLength(10);
    expect(path.points[0]?.position.x).toBeCloseTo(0);
    expect(path.points[0]?.position.y).toBeCloseTo(-100);
    expect(
      Math.hypot(path.points[1]?.position.x ?? 0, path.points[1]?.position.y ?? 0),
    ).toBeCloseTo(40);
  });

  it("la boîte suit une taille animée", () => {
    const shape: ShapeSource = {
      geometry: {
        kind: "ellipse",
        size: {
          type: "keyframed",
          value: [
            { time: 0, value: { x: 0, y: 0 }, easing: { type: "linear" } },
            { time: s(1), value: { x: 100, y: 50 }, easing: { type: "linear" } },
          ],
        },
      },
      fill: { type: "solid", color: "#ff0000" },
      stroke: null,
    };
    expect(shapeBounds(shape, s(0.5)).width).toBeCloseTo(50);
    expect(shapeBounds(shape, s(1)).height).toBeCloseTo(50);
  });

  it("le tracé SVG d'une forme fermée se referme", () => {
    const d = svgPath(
      geometryPath(defaultShape("polygon", seq).geometry as ShapeSource["geometry"], 0),
    );
    expect(d.startsWith("M")).toBe(true);
    expect(d.endsWith("Z")).toBe(true);
  });

  it("pose une forme sur une nouvelle piste quand aucune piste vidéo n'est libre", () => {
    const p = project([track("v1", "video", []), track("a1", "audio")]);
    const free = addShapeCommands(p, 0, defaultShape("ellipse", seq), undefined, undefined, "sh");
    expect(free?.commands).toEqual([
      expect.objectContaining({ type: "AddShape", id: "sh", track: "v1", at: 0 }),
    ]);
    const busy = project([track("v1", "video", [clip("c", "m", 0, 10)]), track("a1", "audio")]);
    const added = addShapeCommands(
      busy,
      0,
      defaultShape("ellipse", seq),
      undefined,
      undefined,
      "sh",
    );
    expect(added?.commands[0]).toEqual(expect.objectContaining({ type: "AddTrack", index: 0 }));
    expect(added?.commands[1]).toEqual(expect.objectContaining({ type: "AddShape", id: "sh" }));
  });
});

describe("peinture d'une forme", () => {
  it("un dégradé linéaire traverse la boîte selon son angle et le relit", () => {
    const paint = makePaint(
      "linear_gradient",
      "#000000",
      "#FFFFFF",
      { width: 200, height: 100 },
      90,
    );
    expect(paint).toMatchObject({ start: { x: -0, y: -50 }, end: { x: 0, y: 50 } });
    expect(gradientAngle(paint)).toBe(90);
    expect(
      gradientAngle(
        makePaint("linear_gradient", "#000000", "#FFFFFF", { width: 200, height: 100 }, 0),
      ),
    ).toBe(0);
  });

  it("un dégradé radial part du centre jusqu'au plus grand côté, couleurs gardées", () => {
    const paint = makePaint("radial_gradient", "#FF0000", "#0000FF", { width: 300, height: 100 });
    expect(paint).toMatchObject({ center: { x: 0, y: 0 }, radius: 150 });
    expect([paintColor(paint), paintEndColor(paint)]).toEqual(["#FF0000", "#0000FF"]);
  });
});

describe("morphing d'un tracé libre (miroir de path.rs)", () => {
  it("un tracé animé suit le morphing : valeurs de référence de Rust", () => {
    const from = {
      closed: false,
      points: [
        { position: { x: -100, y: 0 }, in_handle: { x: 0, y: 0 }, out_handle: { x: 0, y: 0 } },
        { position: { x: 100, y: 0 }, in_handle: { x: -40, y: 0 }, out_handle: { x: 0, y: 0 } },
      ],
    };
    const to = {
      closed: false,
      points: [
        { position: { x: -200, y: 50 }, in_handle: { x: 0, y: 0 }, out_handle: { x: 0, y: 0 } },
        { position: { x: 300, y: -100 }, in_handle: { x: 0, y: 80 }, out_handle: { x: 0, y: 0 } },
      ],
    };
    const half = pathAt(
      {
        type: "keyframed",
        value: [
          { time: 0, value: from, easing: { type: "ease_in" } },
          { time: 2 * FLICKS_PER_SECOND, value: to, easing: { type: "linear" } },
        ],
      },
      FLICKS_PER_SECOND,
    );
    const p = half.points[1];
    expect(p?.position.x).toBeCloseTo(163.071, 2);
    expect(p?.position.y).toBeCloseTo(-31.536, 2);
    expect(p?.inHandle.x).toBeCloseTo(-27.386, 2);
    expect(p?.inHandle.y).toBeCloseTo(25.229, 2);
  });
});
