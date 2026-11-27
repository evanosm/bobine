import type { Clip, Crop } from "../../bindings";
import { behaviorMotionAt } from "../../project/behaviors";
import { type Motion, motionAt } from "../../project/motion";
import { applyFrame, type ParentFrame, turnBack } from "../../project/parenting";
import { boxLocal, boxPoint, type OrientedBox } from "../ai/pick/viewerPick";

/**
 * Géométrie des gestes du viewer (pure, testée) : redimensionner depuis une poignée du
 * rectangle orienté, recadrer, et aimanter un déplacement aux bords et au centre du cadre et
 * des autres calques. Coordonnées écran (pixels CSS) ; positions en pixels de séquence.
 */
export type Handle = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w";

/** Position de chaque poignée dans le repère du rectangle (0 à 1). */
export const HANDLE_UV: Record<Handle, [number, number]> = {
  nw: [0, 0],
  n: [0.5, 0],
  ne: [1, 0],
  e: [1, 0.5],
  se: [1, 1],
  s: [0.5, 1],
  sw: [0, 1],
  w: [0, 0.5],
};

export const HANDLES = Object.keys(HANDLE_UV) as Handle[];

type Point = { x: number; y: number };

export type ScaleInput = {
  /** Rectangle orienté VISIBLE au début du geste (écran) : ses coins et bords sont les poignées. */
  box: OrientedBox;
  /** Centre de l'image entière à l'écran (différent de celui de `box` si elle est recadrée). */
  center?: Point;
  handle: Handle;
  /** Alt / Option : des deux côtés (autour du centre) ; sinon le côté opposé reste en place. */
  symmetric: boolean;
  pointer: Point;
  scale: number;
  position: Point;
  anchor: Point;
  /** Ajustement du média au cadre (`Layer.fit`). */
  fit: number;
  /** Pixels d'écran par pixel de séquence. */
  toScreen: number;
  /** Rotation et échelles séparées du clip, pour la compensation d'ancre. */
  localRotation?: number;
  scaleXy?: Point;
  /** Repère des parents du clip (0.5) : le glissement du centre y est ramené. */
  parent?: ParentFrame;
};

const round3 = (v: number) => Math.round(v * 1000) / 1000;

/**
 * Nouvelle échelle et nouvelle position quand on tire une poignée. L'échelle reste uniforme
 * (une seule propriété `scale`) : on projette le pointeur sur l'axe pivot → poignée. Le pivot
 * (coin ou bord opposé, ou le centre avec Alt) ne bouge pas à l'écran.
 */
export function scaleFromHandle(input: ScaleInput): { scale: number; position: Point } {
  const { box, handle, symmetric, pointer, scale, position, anchor, fit, toScreen } = input;
  const center = input.center ?? { x: box.cx, y: box.cy };
  const [hu, hv] = HANDLE_UV[handle];
  const pivot = symmetric ? boxPoint(box, 0.5, 0.5) : boxPoint(box, 1 - hu, 1 - hv);
  const grip = boxPoint(box, hu, hv);
  const axis = { x: grip.x - pivot.x, y: grip.y - pivot.y };
  const length2 = Math.max(1e-6, axis.x * axis.x + axis.y * axis.y);
  const along = ((pointer.x - pivot.x) * axis.x + (pointer.y - pivot.y) * axis.y) / length2;
  const nextScale = Math.max(0.01, round3(scale * along));
  const ratio = nextScale / scale;
  // Le centre se rapproche ou s'éloigne du pivot dans le même rapport.
  const screenShift = {
    x: (pivot.x + (center.x - pivot.x) * ratio - center.x) / toScreen,
    y: (pivot.y + (center.y - pivot.y) * ratio - center.y) / toScreen,
  };
  const worldShift = input.parent ? turnBack(input.parent, screenShift) : screenShift;
  // Avec une ancre décalée, le rendu met le calque à l'échelle autour de l'ancre : on
  // compense pour que seul le pivot choisi reste fixe.
  const a = ((input.localRotation ?? box.rotation) * Math.PI) / 180;
  const k = fit * (nextScale - scale);
  const ax = anchor.x * (input.scaleXy?.x ?? 1);
  const ay = anchor.y * (input.scaleXy?.y ?? 1);
  const anchorShift = {
    x: k * (ax * Math.cos(a) - ay * Math.sin(a)),
    y: k * (ax * Math.sin(a) + ay * Math.cos(a)),
  };
  return {
    scale: nextScale,
    position: {
      x: Math.round(position.x + worldShift.x + anchorShift.x),
      y: Math.round(position.y + worldShift.y + anchorShift.y),
    },
  };
}

/** Côtés recadrés par une poignée : un bord, ou deux pour un coin. */
export function cropSides(handle: Handle): (keyof Crop)[] {
  const sides: (keyof Crop)[] = [];
  if (handle.includes("w")) sides.push("left");
  if (handle.includes("e")) sides.push("right");
  if (handle.includes("n")) sides.push("top");
  if (handle.includes("s")) sides.push("bottom");
  return sides;
}

/**
 * Recadrage par une poignée (Cmd / Ctrl, ou mode recadrage) : le bord suit le pointeur dans le
 * repère du calque, rotation comprise. Fractions de l'image affichée, comme `SetCrop`.
 */
export function cropFromHandle(
  box: OrientedBox,
  handle: Handle,
  pointer: Point,
  start: Crop,
): Crop {
  const { u, v } = boxLocal(box, pointer.x, pointer.y);
  const next: Crop = { ...start };
  const clamp = (value: number, other: number | null | undefined) =>
    Math.round(Math.min(0.98 - (other ?? 0), Math.max(0, value)) * 1000) / 1000;
  for (const side of cropSides(handle)) {
    if (side === "left") next.left = clamp(u, next.right);
    if (side === "right") next.right = clamp(1 - u, next.left);
    if (side === "top") next.top = clamp(v, next.bottom);
    if (side === "bottom") next.bottom = clamp(1 - v, next.top);
  }
  return next;
}

export type Rect = { x: number; y: number; width: number; height: number };
export type SnapTargets = { x: number[]; y: number[] };

/** Distance d'aimantation (pixels d'écran). */
export const SNAP_PX = 6;

/** Bords et centre d'un rectangle : les points d'accroche. */
export function snapTargetsOf(rects: Rect[]): SnapTargets {
  return {
    x: rects.flatMap((r) => [r.x, r.x + r.width / 2, r.x + r.width]),
    y: rects.flatMap((r) => [r.y, r.y + r.height / 2, r.y + r.height]),
  };
}

/**
 * Aimante un rectangle déplacé : ses bords ou son centre se collent au repère le plus proche
 * (à moins de `SNAP_PX`), indépendamment sur chaque axe. Renvoie le décalage à appliquer et les
 * repères à dessiner.
 */
export function snapMove(
  rect: Rect,
  targets: SnapTargets,
): { dx: number; dy: number; guideX: number | null; guideY: number | null } {
  const best = (points: number[], wanted: number[]) => {
    let found: { delta: number; at: number } | null = null;
    for (const p of points) {
      for (const t of wanted) {
        const delta = t - p;
        if (Math.abs(delta) <= SNAP_PX && (!found || Math.abs(delta) < Math.abs(found.delta))) {
          found = { delta, at: t };
        }
      }
    }
    return found;
  };
  const x = best([rect.x, rect.x + rect.width / 2, rect.x + rect.width], targets.x);
  const y = best([rect.y, rect.y + rect.height / 2, rect.y + rect.height], targets.y);
  return { dx: x?.delta ?? 0, dy: y?.delta ?? 0, guideX: x?.at ?? null, guideY: y?.at ?? null };
}

export type AnchorInput = {
  anchor: Point;
  position: Point;
  /** Ajustement du média au cadre (`Layer.fit`). */
  fit: number;
  scale: number;
  scaleXy: Point;
  /** Rotation du clip (degrés, horaire). */
  rotation: number;
  /** Déplacement du pointeur en pixels de séquence. */
  delta: Point;
};

/**
 * Déplace le point d'ancrage (pixels du média) sans bouger l'image. Le rendu place un point `l`
 * du média en `position + fit·anchor + R·K·(l − anchor)` (R rotation, K = fit·échelle·échelle
 * séparée) : garder l'image en place demande `position' = position + (fit·I − R·K)(anchor − anchor')`.
 * Avec `anchor' = anchor + (R·K)⁻¹·delta` (l'ancre suit le pointeur), cela donne
 * `position' = position + delta − fit·(anchor' − anchor)`. Calculé pour la valeur à l'instant
 * courant : si échelle ou rotation sont animées, l'image saute un peu aux autres instants.
 */
export function moveAnchor(input: AnchorInput): { anchor: Point; position: Point } {
  const { anchor, position, fit, delta } = input;
  const r = (input.rotation * Math.PI) / 180;
  const k = Math.max(1e-6, fit * input.scale);
  // R⁻¹·delta, puis division par K.
  const rx = delta.x * Math.cos(r) + delta.y * Math.sin(r);
  const ry = -delta.x * Math.sin(r) + delta.y * Math.cos(r);
  const da = {
    x: rx / Math.max(1e-6, k * input.scaleXy.x),
    y: ry / Math.max(1e-6, k * input.scaleXy.y),
  };
  const round2 = (v: number) => Math.round(v * 100) / 100;
  const next = { x: round2(anchor.x + da.x), y: round2(anchor.y + da.y) };
  return {
    anchor: next,
    position: {
      x: position.x + delta.x - fit * (next.x - anchor.x),
      y: position.y + delta.y - fit * (next.y - anchor.y),
    },
  };
}

/** Distance d'écran (px CSS) en deçà de laquelle un clic sur un calque ne le transforme pas. */
const DRAG_THRESHOLD = 3;

export function pastDragThreshold(dx: number, dy: number): boolean {
  return Math.hypot(dx, dy) >= DRAG_THRESHOLD;
}

/**
 * Écart entre deux angles (degrés) ramené dans ]-180, 180] : additionné à chaque mouvement, il
 * donne une rotation continue, sans saut de 360° quand le pointeur passe derrière le centre.
 */
export function angleStep(from: number, to: number): number {
  const d = ((((to - from + 180) % 360) + 360) % 360) - 180;
  return d === -180 ? 180 : d;
}

/**
 * Transform d'un clip tel que le rendu le dessine à `local` (0.6) : le sien plus le mouvement de
 * ses comportements (`behaviors.rs::motion_at`, ajouté dans `layer_for`), avant les parents.
 */
export function shownMotion(clip: Clip, local: number): Motion {
  const own = motionAt(clip, local);
  const extra = behaviorMotionAt(clip, local);
  return {
    ...own,
    position: { x: own.position.x + extra.dx, y: own.position.y + extra.dy },
    scale: own.scale * extra.scale,
    rotation: own.rotation + extra.rotation,
  };
}

/**
 * Le point d'ancrage (pivot de l'échelle et de la rotation) dans le repère de la séquence :
 * `position + fit·ancre`, comportements compris, passé par les parents. Même formule que
 * `render/layout.rs` et `viewerPick.ts`.
 */
export function pivotPoint(clip: Clip, local: number, fit: number, parent: ParentFrame): Point {
  const m = shownMotion(clip, local);
  return applyFrame(parent, {
    x: m.position.x + fit * m.anchor.x,
    y: m.position.y + fit * m.anchor.y,
  });
}
