import { createStore } from "../../lib/store";
import type { Space } from "../../project/masks";
import { type ViewerTool, viewerToolStore } from "../../project/maskTools";
import type { Point } from "../../project/motion";
import type { EvaluatedPath, PathPoint } from "../../project/shapes";
import { boxLocal, boxPoint, type Layer } from "../ai/pick/viewerPick";

/**
 * Plume (0.6) : ce qu'on dessine dans le viewer, sans React (testé dans `pen.test.ts`). Un clic
 * pose un coin, un glisser tire les tangentes d'un point lisse, un clic sur le premier point
 * ferme, Échap ou Entrée finit ; Maj contraint à 45°. Les points sont dans le repère de la
 * cible (forme : pixels de séquence depuis le centre du cadre ; masque : repère du calque).
 */

/** Ce que la plume dessine : une forme libre, ou un masque d'un clip. */
export type PenTarget = { kind: "shape" } | { kind: "mask"; clip: string };

/** Plume active (`null` : pas de plume). */
export const penStore = createStore<PenTarget | null>(null);

/** Masque dont on édite le tracé dans le viewer (`clip`, `mask`). */
export const maskEditStore = createStore<{ clip: string; mask: string } | null>(null);

/** Distance (pixels d'écran) en dessous de laquelle un clic tombe sur un point. */
export const PEN_HIT = 8;

const ZERO: Point = { x: 0, y: 0 };

/** `to` ramené sur la direction la plus proche de `from` parmi les huit à 45°. */
export function constrain45(from: Point, to: Point): Point {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const step = Math.PI / 4;
  const angle = Math.round(Math.atan2(dy, dx) / step) * step;
  const length = Math.hypot(dx, dy) * Math.cos(Math.atan2(dy, dx) - angle);
  return { x: from.x + Math.cos(angle) * length, y: from.y + Math.sin(angle) * length };
}

/** Pose un coin à `at` (contraint à 45° depuis le point précédent avec Maj). */
export function addCorner(points: PathPoint[], at: Point, shift: boolean): PathPoint[] {
  const last = points.at(-1);
  const position = shift && last ? constrain45(last.position, at) : at;
  return [...points, { position, inHandle: ZERO, outHandle: ZERO }];
}

/** Glisser depuis le dernier point : tangentes symétriques vers `to` (45° avec Maj). */
export function dragHandle(points: PathPoint[], to: Point, shift: boolean): PathPoint[] {
  const last = points.at(-1);
  if (!last) return points;
  const end = shift ? constrain45(last.position, to) : to;
  const out = { x: end.x - last.position.x, y: end.y - last.position.y };
  return [...points.slice(0, -1), { ...last, outHandle: out, inHandle: { x: -out.x, y: -out.y } }];
}

/** Le clic (écran) tombe-t-il sur le premier point, de quoi fermer le tracé ? */
export function closesOn(points: PathPoint[], screen: Point, space: Space): boolean {
  const first = points[0];
  if (!first || points.length < 2) return false;
  const p = space.toScreen(first.position);
  return Math.hypot(p.x - screen.x, p.y - screen.y) <= PEN_HIT;
}

/**
 * Forme libre posée : son centre (milieu de la boîte des points, pixels de séquence) et le
 * tracé relatif à ce centre (le rendu centre l'image d'une forme sur sa position).
 */
export function centeredPath(path: EvaluatedPath): { center: Point; path: EvaluatedPath } {
  const xs = path.points.map((p) => p.position.x);
  const ys = path.points.map((p) => p.position.y);
  const center = {
    x: (Math.min(...xs) + Math.max(...xs)) / 2,
    y: (Math.min(...ys) + Math.max(...ys)) / 2,
  };
  return {
    center,
    path: {
      closed: path.closed,
      points: path.points.map((p) => ({
        ...p,
        position: { x: p.position.x - center.x, y: p.position.y - center.y },
      })),
    },
  };
}

/**
 * Repère des masques d'un calque du viewer : pixels de séquence à l'échelle 1 depuis son centre
 * (le média ajusté au cadre), comme le rendu (`GraphicLayers::prepare_masks`). Le rectangle
 * orienté `fullBox` porte position, échelle, rotation, parents et caméra.
 */
export function layerSpace(layer: Pick<Layer, "fullBox" | "base" | "fit">): Space {
  const w = Math.max(1e-6, layer.base.width * layer.fit);
  const h = Math.max(1e-6, layer.base.height * layer.fit);
  return {
    toScreen: (p) => boxPoint(layer.fullBox, p.x / w + 0.5, p.y / h + 0.5),
    fromScreen: (p) => {
      const { u, v } = boxLocal(layer.fullBox, p.x, p.y);
      return { x: (u - 0.5) * w, y: (v - 0.5) * h };
    },
  };
}

/** Le tracé en `d` SVG à l'écran. */
export function screenPath(path: EvaluatedPath, space: Space): string {
  const n = path.points.length;
  const first = path.points[0];
  if (!first) return "";
  const f = (p: Point) => `${p.x.toFixed(1)} ${p.y.toFixed(1)}`;
  const abs = (p: PathPoint, h: Point) =>
    space.toScreen({ x: p.position.x + h.x, y: p.position.y + h.y });
  let d = `M ${f(space.toScreen(first.position))}`;
  const count = path.closed ? n : n - 1;
  for (let i = 0; i < count; i++) {
    const a = path.points[i];
    const b = path.points[(i + 1) % n];
    if (!a || !b) continue;
    d += ` C ${f(abs(a, a.outHandle))} ${f(abs(b, b.inHandle))} ${f(space.toScreen(b.position))}`;
  }
  return path.closed ? `${d} Z` : d;
}

/** Déplace le point `index` (ses tangentes suivent). */
export function movePoint(path: EvaluatedPath, index: number, to: Point): EvaluatedPath {
  return {
    ...path,
    points: path.points.map((p, i) => (i === index ? { ...p, position: to } : p)),
  };
}

/**
 * Tire une tangente du point `index` vers `to` (absolu). Un point lisse (deux tangentes
 * opposées) le reste : l'autre tangente tourne avec, sa longueur gardée ; Alt les sépare.
 */
export function moveHandle(
  path: EvaluatedPath,
  index: number,
  side: "in" | "out",
  to: Point,
  alt: boolean,
): EvaluatedPath {
  return {
    ...path,
    points: path.points.map((p, i) => {
      if (i !== index) return p;
      const handle = { x: to.x - p.position.x, y: to.y - p.position.y };
      const other = side === "out" ? p.inHandle : p.outHandle;
      const mine = side === "out" ? p.outHandle : p.inHandle;
      const otherLength = Math.hypot(other.x, other.y);
      const smooth =
        otherLength > 1e-6 &&
        Math.hypot(mine.x, mine.y) > 1e-6 &&
        Math.abs(mine.x * other.y - mine.y * other.x) <
          1e-3 * otherLength * Math.hypot(mine.x, mine.y) &&
        mine.x * other.x + mine.y * other.y < 0;
      const length = Math.hypot(handle.x, handle.y);
      const mirrored =
        smooth && !alt && length > 1e-6
          ? { x: (-handle.x / length) * otherLength, y: (-handle.y / length) * otherLength }
          : other;
      return side === "out"
        ? { ...p, outHandle: handle, inHandle: mirrored }
        : { ...p, inHandle: handle, outHandle: mirrored };
    }),
  };
}

/**
 * Double-clic sur un point : un coin devient lisse (tangentes le long de ses voisins, au tiers
 * de leur distance), un point lisse redevient un coin.
 */
export function togglePoint(path: EvaluatedPath, index: number): EvaluatedPath {
  const n = path.points.length;
  return {
    ...path,
    points: path.points.map((p, i) => {
      if (i !== index) return p;
      const hasHandles =
        Math.hypot(p.inHandle.x, p.inHandle.y) > 1e-6 ||
        Math.hypot(p.outHandle.x, p.outHandle.y) > 1e-6;
      if (hasHandles) return { ...p, inHandle: ZERO, outHandle: ZERO };
      const prev = path.points[(i - 1 + n) % n] ?? p;
      const next = path.points[(i + 1) % n] ?? p;
      const dx = next.position.x - prev.position.x;
      const dy = next.position.y - prev.position.y;
      const length = Math.hypot(dx, dy) || 1;
      const reach =
        (Math.hypot(next.position.x - p.position.x, next.position.y - p.position.y) +
          Math.hypot(prev.position.x - p.position.x, prev.position.y - p.position.y)) /
        6;
      const out = { x: (dx / length) * reach, y: (dy / length) * reach };
      return { ...p, outHandle: out, inHandle: { x: -out.x, y: -out.y } };
    }),
  };
}

/** Choisir un outil de forme (ou la sélection) : la plume se range. */
export function chooseTool(tool: ViewerTool): void {
  penStore.set(null);
  viewerToolStore.set(tool);
}

/**
 * Outil Plume (G) : sur le calque choisi qui prend des masques, un masque ; sinon une forme libre.
 * Une seconde fois : la ranger.
 */
export function togglePenTool(target: string | null): void {
  viewerToolStore.set("select");
  penStore.set(penStore.get() ? null : target ? { kind: "mask", clip: target } : { kind: "shape" });
}
