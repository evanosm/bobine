import type { Sequence, ShapeSource_Deserialize } from "../bindings";
import { createStore } from "../lib/store";
import type { Point } from "./motion";
import { defaultShape, type EvaluatedPath, geometryPath, type ShapeKind } from "./shapes";

/**
 * Outils de dessin du viewer (barre d'outils, à la façon d'After Effects) : géométrie pure,
 * testée dans `maskTools.test.ts`. Un glisser sur le calque choisi pose un masque (repère du
 * calque), sans calque qui prenne des masques il pose une forme (pixels de séquence depuis le
 * centre du cadre). Rectangle et ellipse se tirent d'un coin (Alt : depuis le centre, Maj :
 * carré ou cercle) ; polygone et étoile toujours depuis le centre, comme dans After Effects.
 */

/** Outil de forme choisi dans la barre ; `select` = poignées et gestes habituels du viewer. */
export type ViewerTool = "select" | ShapeKind;

export const SHAPE_TOOLS: readonly ShapeKind[] = ["rectangle", "ellipse", "polygon", "star"];

export const viewerToolStore = createStore<ViewerTool>("select");

/** Contours des masques montrés dans le viewer (menu « … », comme le bouton d'After Effects). */
export const maskOutlinesStore = createStore(true);

/** Outil suivant de la ronde des formes (Q dans After Effects) ; la première depuis `select`. */
export function nextShapeTool(current: ViewerTool): ShapeKind {
  const index = current === "select" ? -1 : SHAPE_TOOLS.indexOf(current);
  return SHAPE_TOOLS[(index + 1) % SHAPE_TOOLS.length] ?? "rectangle";
}

/** Plus petit glisser (unités du repère) qui pose une forme : en dessous, c'est un clic. */
export const MIN_DRAWN = 2;

/** Polygone et étoile tirés à la souris : les mêmes réglages que les formes de base. */
const POLYGON_SIDES = 6;
const STAR_POINTS = 5;
const STAR_INNER = 0.45;

/** Ce que décrit un glisser : centre, taille (rectangle, ellipse) ou rayon (polygone, étoile). */
export type Drawn = { kind: ShapeKind; center: Point; size: Point; radius: number };

/**
 * Le glisser de `from` à `to` (même repère) : coin à coin, ou depuis le centre avec Alt ; Maj
 * garde des côtés égaux. Polygone et étoile partent toujours du centre (rayon = distance).
 */
export function drawnShape(
  kind: ShapeKind,
  from: Point,
  to: Point,
  keys: { shift: boolean; alt: boolean },
): Drawn {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  if (kind === "polygon" || kind === "star") {
    const radius = Math.hypot(dx, dy);
    return { kind, center: from, size: { x: radius * 2, y: radius * 2 }, radius };
  }
  let w = Math.abs(dx);
  let h = Math.abs(dy);
  if (keys.shift) w = h = Math.max(w, h);
  const sx = dx < 0 ? -1 : 1;
  const sy = dy < 0 ? -1 : 1;
  if (keys.alt) {
    return { kind, center: from, size: { x: w * 2, y: h * 2 }, radius: Math.max(w, h) };
  }
  return {
    kind,
    center: { x: from.x + (sx * w) / 2, y: from.y + (sy * h) / 2 },
    size: { x: w, y: h },
    radius: Math.max(w, h) / 2,
  };
}

/** Le glisser est-il assez grand pour poser une forme ? */
export function bigEnough(drawn: Drawn): boolean {
  return drawn.kind === "polygon" || drawn.kind === "star"
    ? drawn.radius >= MIN_DRAWN
    : drawn.size.x >= MIN_DRAWN && drawn.size.y >= MIN_DRAWN;
}

/** Géométrie paramétrique d'une forme tirée (pour un clip forme). */
function geometryOf(drawn: Drawn): ShapeSource_Deserialize["geometry"] {
  const fixed = <T>(value: T) => ({ type: "static" as const, value });
  const r = Math.round(drawn.radius);
  switch (drawn.kind) {
    case "rectangle":
      return {
        kind: "rectangle",
        size: fixed({ x: Math.round(drawn.size.x), y: Math.round(drawn.size.y) }),
        corner_radius: fixed(0),
      };
    case "ellipse":
      return {
        kind: "ellipse",
        size: fixed({ x: Math.round(drawn.size.x), y: Math.round(drawn.size.y) }),
      };
    case "polygon":
      return { kind: "polygon", sides: POLYGON_SIDES, radius: fixed(r) };
    case "star":
      return {
        kind: "star",
        points: STAR_POINTS,
        radius: fixed(r),
        inner_radius: fixed(Math.round(r * STAR_INNER)),
      };
  }
}

/**
 * Tracé fermé d'une forme tirée, dans le repère du glisser (pour un masque) : la géométrie
 * paramétrique posée sur son centre.
 */
export function drawnPath(drawn: Drawn): EvaluatedPath {
  // Rectangle : quatre coins (la géométrie à coins arrondis en double chaque coin à rayon nul,
  // des sommets superposés qu'on attraperait l'un pour l'autre).
  const zero = { x: 0, y: 0 };
  const w = drawn.size.x / 2;
  const h = drawn.size.y / 2;
  const path =
    drawn.kind === "rectangle"
      ? {
          closed: true,
          points: [
            { x: -w, y: -h },
            { x: w, y: -h },
            { x: w, y: h },
            { x: -w, y: h },
          ].map((position) => ({ position, inHandle: zero, outHandle: zero })),
        }
      : geometryPath(geometryOf(drawn), 0);
  return {
    closed: true,
    points: path.points.map((p) => ({
      ...p,
      position: { x: p.position.x + drawn.center.x, y: p.position.y + drawn.center.y },
    })),
  };
}

/**
 * Forme tirée sans calque à masquer : la forme de base (couleurs comprises) avec la géométrie du
 * glisser, et sa position (pixels de séquence depuis le centre du cadre, comme `AddShape`).
 */
export function drawnShapeSource(
  drawn: Drawn,
  sequence: Pick<Sequence, "width" | "height">,
): { shape: ShapeSource_Deserialize; position: Point } {
  return {
    shape: { ...defaultShape(drawn.kind, sequence), geometry: geometryOf(drawn) },
    position: { x: Math.round(drawn.center.x), y: Math.round(drawn.center.y) },
  };
}
