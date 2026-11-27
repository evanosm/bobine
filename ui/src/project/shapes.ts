import type {
  Animatable,
  BezierPath,
  BezierPath_Serialize,
  Clip,
  Command_Deserialize,
  Project,
  Sequence,
  ShapeGeometry,
  ShapePaint,
  ShapeSource,
  ShapeSource_Deserialize,
  Vec2,
} from "../bindings";
import { newId } from "../lib/store";
import { secondsToFlicks, snapToFrame } from "../time";
import { freeVideoTrack } from "./graphics";
import { lerpAt, numberAt, type Point, vecAt } from "./motion";
import { rangeIsFree } from "./placement";
import { activeSequence } from "./useProject";

/**
 * Formes (0.6) côté UI : la géométrie évaluée comme `crates/core/src/shapes.rs::geometry_path`
 * (même tracé, pour les vignettes et la boîte de l'overlay), une forme par défaut, et la
 * transaction qui la pose. Repère : pixels de séquence, origine au centre du clip, y vers le bas.
 * Le rendu Rust dessine un calque CENTRÉ sur cette origine : le centre de la boîte de l'overlay
 * est la position du clip.
 */

export type ShapeKind = "rectangle" | "ellipse" | "polygon" | "star";

export const SHAPE_KINDS: ShapeKind[] = ["rectangle", "ellipse", "polygon", "star"];

/** Couleur de départ d'une forme (rouge Bobine de la DA). */
export const SHAPE_ACCENT = "#E5484D";

/** Point de Bézier évalué : position et poignées RELATIVES (comme `BezierPoint`). */
export type PathPoint = { position: Point; inHandle: Point; outHandle: Point };
export type EvaluatedPath = { points: PathPoint[]; closed: boolean };

/** Poignée d'un quart de cercle en Bézier cubique (4/3 · (√2 − 1)), `shapes.rs::KAPPA`. */
const KAPPA = 0.5522848;

const xy = (v: Vec2 | null | undefined): Point => ({ x: v?.x ?? 0, y: v?.y ?? 0 });

function pt(
  x: number,
  y: number,
  inHandle: [number, number] = [0, 0],
  outHandle: [number, number] = [0, 0],
): PathPoint {
  return {
    position: { x, y },
    inHandle: { x: inHandle[0], y: inHandle[1] },
    outHandle: { x: outHandle[0], y: outHandle[1] },
  };
}

function rectangle(size: Point, cornerRadius: number): EvaluatedPath {
  const w = Math.max(0, size.x) / 2;
  const h = Math.max(0, size.y) / 2;
  const r = Math.min(Math.max(cornerRadius, 0), Math.min(w, h));
  const k = r * KAPPA;
  return {
    closed: true,
    points: [
      pt(w - r, -h, [0, 0], [k, 0]),
      pt(w, -h + r, [0, -k]),
      pt(w, h - r, [0, 0], [0, k]),
      pt(w - r, h, [k, 0]),
      pt(-w + r, h, [0, 0], [-k, 0]),
      pt(-w, h - r, [0, k]),
      pt(-w, -h + r, [0, 0], [0, -k]),
      pt(-w + r, -h, [-k, 0]),
    ],
  };
}

function ellipse(size: Point): EvaluatedPath {
  const rx = Math.max(0, size.x) / 2;
  const ry = Math.max(0, size.y) / 2;
  const kx = rx * KAPPA;
  const ky = ry * KAPPA;
  return {
    closed: true,
    points: [
      pt(0, -ry, [-kx, 0], [kx, 0]),
      pt(rx, 0, [0, -ky], [0, ky]),
      pt(0, ry, [kx, 0], [-kx, 0]),
      pt(-rx, 0, [0, ky], [0, -ky]),
    ],
  };
}

/** `count` coins réguliers, le premier en haut, sens horaire. */
function regular(count: number, radius: (i: number) => number): EvaluatedPath {
  const step = (2 * Math.PI) / count;
  const points: PathPoint[] = [];
  for (let i = 0; i < count; i++) {
    const angle = -Math.PI / 2 + step * i;
    const r = radius(i);
    points.push(pt(r * Math.cos(angle), r * Math.sin(angle)));
  }
  return { closed: true, points };
}

const num = (anim: Animatable<number | null> | undefined, local: number, fallback = 0) =>
  anim ? numberAt(anim, local) : fallback;

/** Le tracé d'une géométrie à `local` (flicks relatifs au clip). */
export function geometryPath(geometry: ShapeGeometry, local: number): EvaluatedPath {
  switch (geometry.kind) {
    case "rectangle":
      return rectangle(vecAt(geometry.size, local), num(geometry.corner_radius, local));
    case "ellipse":
      return ellipse(vecAt(geometry.size, local));
    case "polygon": {
      const r = Math.max(0, num(geometry.radius, local));
      return regular(geometry.sides, () => r);
    }
    case "star": {
      const outer = Math.max(0, num(geometry.radius, local));
      const inner = Math.max(0, num(geometry.inner_radius, local));
      return regular(geometry.points * 2, (i) => (i % 2 === 0 ? outer : inner));
    }
    case "path":
      return pathAt(geometry.path, local);
  }
}

/** Un tracé reçu de Rust, évalué (poignées absentes = coin net). */
export function evaluatedPath(value: BezierPath | null | undefined): EvaluatedPath {
  return {
    closed: value?.closed ?? false,
    points: (value?.points ?? []).map((p) => ({
      position: xy(p.position),
      inHandle: xy(p.in_handle),
      outHandle: xy(p.out_handle),
    })),
  };
}

function lerpPoint(a: Point, b: Point, k: number): Point {
  return { x: a.x + (b.x - a.x) * k, y: a.y + (b.y - a.y) * k };
}

/**
 * Tracé animé à `local` (morphing), point à point avec l'easing de la keyframe de départ, comme
 * `impl Lerp for BezierPath` (`path.rs`). Deux tracés de formes différentes : la valeur saute.
 * Valeurs de référence communes avec le test Rust `a_morph_gives_the_reference_values_…`.
 */
export function pathAt(anim: Animatable<BezierPath>, local: number): EvaluatedPath {
  return lerpAt(
    anim,
    local,
    evaluatedPath,
    (a, b, k): EvaluatedPath => {
      if (a.points.length !== b.points.length || a.closed !== b.closed) return k < 1 ? a : b;
      return {
        closed: a.closed,
        points: a.points.map((p, i) => {
          const q = b.points[i] ?? p;
          return {
            position: lerpPoint(p.position, q.position, k),
            inHandle: lerpPoint(p.inHandle, q.inHandle, k),
            outHandle: lerpPoint(p.outHandle, q.outHandle, k),
          };
        }),
      };
    },
    { closed: false, points: [] },
  );
}

/** Épaisseur du contour à `local` (0 sans contour). */
export function strokeWidthAt(shape: ShapeSource, local: number): number {
  return shape.stroke ? Math.max(0, num(shape.stroke.width, local)) : 0;
}

/**
 * Taille VISUELLE d'une forme à `local` (pixels de séquence) : boîte symétrique autour du centre
 * du clip qui contient tous les points de contrôle, plus l'épaisseur du contour.
 */
export function shapeBounds(shape: ShapeSource, local: number): { width: number; height: number } {
  const path = geometryPath(shape.geometry, local);
  let hx = 0;
  let hy = 0;
  for (const p of path.points) {
    for (const v of [
      p.position,
      { x: p.position.x + p.inHandle.x, y: p.position.y + p.inHandle.y },
      { x: p.position.x + p.outHandle.x, y: p.position.y + p.outHandle.y },
    ]) {
      hx = Math.max(hx, Math.abs(v.x));
      hy = Math.max(hy, Math.abs(v.y));
    }
  }
  const stroke = strokeWidthAt(shape, local);
  return { width: 2 * hx + stroke, height: 2 * hy + stroke };
}

/** Le tracé en SVG (attribut `d`), pour les vignettes. */
export function svgPath(path: EvaluatedPath): string {
  const [first] = path.points;
  if (!first) return "";
  const n = path.points.length;
  const f = (v: number) => Math.round(v * 100) / 100;
  let d = `M${f(first.position.x)} ${f(first.position.y)}`;
  const count = path.closed ? n : n - 1;
  for (let i = 0; i < count; i++) {
    const a = path.points[i];
    const b = path.points[(i + 1) % n];
    if (!a || !b) continue;
    d += ` C${f(a.position.x + a.outHandle.x)} ${f(a.position.y + a.outHandle.y)} ${f(
      b.position.x + b.inHandle.x,
    )} ${f(b.position.y + b.inHandle.y)} ${f(b.position.x)} ${f(b.position.y)}`;
  }
  return path.closed ? `${d} Z` : d;
}

const fixed = <T>(value: T): Animatable<T> => ({ type: "static", value });

/** Une forme de base, à la taille d'un quart du petit côté de la séquence, remplie d'accent. */
export function defaultShape(
  kind: ShapeKind,
  sequence: Pick<Sequence, "width" | "height">,
): ShapeSource_Deserialize {
  const side = Math.round(Math.min(sequence.width, sequence.height) * 0.25);
  const fill: ShapePaint = { type: "solid", color: SHAPE_ACCENT };
  const geometry: ShapeSource_Deserialize["geometry"] = (() => {
    switch (kind) {
      case "rectangle":
        return {
          kind,
          size: fixed({ x: side, y: side }),
          corner_radius: fixed(Math.round(side * 0.08)),
        };
      case "ellipse":
        return { kind, size: fixed({ x: side, y: side }) };
      case "polygon":
        return { kind, sides: 6, radius: fixed(Math.round(side / 2)) };
      case "star":
        return {
          kind,
          points: 5,
          radius: fixed(Math.round(side / 2)),
          inner_radius: fixed(Math.round(side / 4.5)),
        };
    }
  })();
  return { geometry, fill, stroke: null };
}

/**
 * Poser une forme à `seconds` : piste vidéo libre la plus haute (ou celle visée par un dépôt),
 * sinon une nouvelle piste tout en haut, dans la même transaction. Comme `addGraphicCommands`.
 */
export function addShapeCommands(
  project: Project,
  seconds: number,
  shape: ShapeSource_Deserialize,
  position?: Vec2,
  preferredTrack?: string,
  id: string = newId(),
): { commands: Command_Deserialize[]; clip: string } | null {
  const sequence = activeSequence(project);
  if (!sequence) return null;
  const at = secondsToFlicks(snapToFrame(Math.max(0, seconds), sequence.fps));
  const duration = project.settings.still_image_duration;
  const commands: Command_Deserialize[] = [];
  const wanted = sequence.tracks.find((t) => t.id === preferredTrack);
  let track =
    wanted && wanted.kind === "video" && !wanted.locked && rangeIsFree(wanted, at, at + duration)
      ? wanted.id
      : freeVideoTrack(sequence, at, at + duration);
  if (!track) {
    track = newId();
    commands.push({ type: "AddTrack", id: track, kind: "video", index: 0, name: null });
  }
  commands.push({
    type: "AddShape",
    id,
    track,
    at,
    duration,
    shape,
    position: position ?? null,
    mode: null,
  });
  return { commands, clip: id };
}

/** La forme d'un clip forme (champs de `ShapeSource` sans `type`), `null` sinon. */
export function shapeOf(clip: Clip): ShapeSource | null {
  if (clip.source.type !== "shape") return null;
  const { type: _type, ...shape } = clip.source;
  return shape;
}

/** Remplacer la forme d'un clip (une transaction, keyframes comprises telles quelles). */
export function setShapeCommand(clip: string, shape: ShapeSource): Command_Deserialize {
  return { type: "SetShape", clip, shape };
}

export type PaintKind = ShapePaint["type"];

/** Couleur principale d'une peinture (celle d'un aplat, ou le premier arrêt d'un dégradé). */
export function paintColor(paint: ShapePaint): string {
  return paint.type === "solid" ? paint.color : (paint.stops[0]?.color ?? SHAPE_ACCENT);
}

/** Seconde couleur d'un dégradé (dernier arrêt), ou une teinte de départ. */
export function paintEndColor(paint: ShapePaint): string {
  return paint.type === "solid" ? "#FFB800" : (paint.stops.at(-1)?.color ?? "#FFB800");
}

/**
 * Angle d'un dégradé linéaire (degrés, 0 = de gauche à droite, 90 = de haut en bas), lu sur ses
 * deux points ; 90 par défaut.
 */
export function gradientAngle(paint: ShapePaint): number {
  if (paint.type !== "linear_gradient") return 90;
  const dx = (paint.end.x ?? 0) - (paint.start.x ?? 0);
  const dy = (paint.end.y ?? 0) - (paint.start.y ?? 0);
  if (dx === 0 && dy === 0) return 90;
  return Math.round((Math.atan2(dy, dx) * 180) / Math.PI);
}

/**
 * Une peinture du type voulu, deux couleurs, ajustée à la boîte `size` de la forme : le dégradé
 * linéaire traverse la forme selon `angle`, le radial part du centre jusqu'au plus grand côté.
 */
export function makePaint(
  kind: PaintKind,
  from: string,
  to: string,
  size: { width: number; height: number },
  angle = 90,
): ShapePaint {
  const stops = [
    { offset: 0, color: from },
    { offset: 1, color: to },
  ];
  if (kind === "solid") return { type: "solid", color: from };
  if (kind === "radial_gradient") {
    const radius = Math.max(1, Math.round(Math.max(size.width, size.height) / 2));
    return { type: "radial_gradient", center: { x: 0, y: 0 }, radius, stops };
  }
  const a = (angle * Math.PI) / 180;
  const cos = Math.cos(a);
  const sin = Math.sin(a);
  const half = (size.width * Math.abs(cos) + size.height * Math.abs(sin)) / 2;
  const round = (v: number) => Math.round(v * 100) / 100;
  return {
    type: "linear_gradient",
    start: { x: round(-cos * half), y: round(-sin * half) },
    end: { x: round(cos * half), y: round(sin * half) },
    stops,
  };
}

/** Tracé envoyé à Rust (poignées relatives, comme `BezierPoint`). */
export function toBezierPath(path: EvaluatedPath): BezierPath_Serialize {
  return {
    closed: path.closed,
    points: path.points.map((p) => ({
      position: { x: p.position.x, y: p.position.y },
      in_handle: { x: p.inHandle.x, y: p.inHandle.y },
      out_handle: { x: p.outHandle.x, y: p.outHandle.y },
    })),
  };
}

/**
 * Forme libre dessinée à la plume (0.6) : un tracé fermé est rempli d'accent, un tracé ouvert
 * n'a qu'un contour (sinon on ne le verrait pas). `path` est relatif au centre de la forme.
 */
export function pathShape(path: EvaluatedPath): ShapeSource_Deserialize {
  return {
    geometry: { kind: "path", path: { type: "static", value: toBezierPath(path) } },
    fill: path.closed ? { type: "solid", color: SHAPE_ACCENT } : null,
    stroke: path.closed
      ? null
      : {
          paint: { type: "solid", color: SHAPE_ACCENT },
          width: { type: "static", value: 6 },
          join: "round",
          cap: "round",
        },
  };
}
