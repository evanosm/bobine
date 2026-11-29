import { type PointerEvent as ReactPointerEvent, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Space } from "../../project/masks";
import type { Point } from "../../project/motion";
import { nearestOnPath, removePoint, splitSegment } from "../../project/pathEdit";
import type { EvaluatedPath } from "../../project/shapes";
import { constrain45, moveHandle, movePoint, screenPath, togglePoint } from "./pen";
import { pastDragThreshold } from "./transformGesture";

type Drag = {
  index: number;
  part: "point" | "in" | "out";
  startX: number;
  startY: number;
  start: Point;
  moved: boolean;
};

/**
 * Points et tangentes d'un tracé (forme libre ou masque, 0.6) dans le viewer : glisser un point
 * le déplace (Maj : à 45° de son départ), glisser une tangente la tire (Alt sépare les deux
 * tangentes d'un point lisse), double-clic ou Alt+clic sur un point le rend lisse ou en coin. Le
 * geste est montré en direct et appliqué au relâchement en une transaction (`onCommit`).
 * Sommets, comme la plume d'After Effects : clic sur un segment = un point de plus, Cmd/Ctrl+clic
 * sur un point = le retirer (`onReshape`, qui change toutes les keyframes du tracé ensemble).
 */
export function PathEditor({
  path,
  space,
  hole,
  onCommit,
  onReshape,
  minPoints,
}: {
  path: EvaluatedPath;
  space: Space;
  hole: React.RefObject<HTMLDivElement | null>;
  onCommit: (path: EvaluatedPath) => void;
  /** Ajout ou retrait d'un sommet, appliqué à tout le tracé (animé ou non). */
  onReshape: (edit: (path: EvaluatedPath) => EvaluatedPath) => void;
  /** Points en dessous desquels on ne retire plus (3 pour un masque fermé). */
  minPoints: number;
}) {
  const { t } = useTranslation();
  const [live, setLive] = useState<EvaluatedPath | null>(null);
  const drag = useRef<Drag | null>(null);
  const lastClick = useRef<{ index: number; at: number } | null>(null);
  const shown = live ?? path;

  const local = (e: ReactPointerEvent): Point => {
    const rect = hole.current?.getBoundingClientRect();
    return { x: e.clientX - (rect?.left ?? 0), y: e.clientY - (rect?.top ?? 0) };
  };

  const down = (index: number, part: Drag["part"]) => (e: ReactPointerEvent<SVGElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    if (part === "point" && (e.metaKey || e.ctrlKey)) {
      if (path.points.length > minPoints) onReshape((p) => removePoint(p, index, minPoints));
      return;
    }
    if (part === "point" && e.altKey) {
      onCommit(togglePoint(path, index));
      return;
    }
    e.currentTarget.setPointerCapture(e.pointerId);
    const p = shown.points[index];
    if (!p) return;
    drag.current = {
      index,
      part,
      startX: e.clientX,
      startY: e.clientY,
      start: p.position,
      moved: false,
    };
  };

  const move = (e: ReactPointerEvent<SVGElement>) => {
    const d = drag.current;
    if (!d) return;
    if (!d.moved && !pastDragThreshold(e.clientX - d.startX, e.clientY - d.startY)) return;
    d.moved = true;
    const at = space.fromScreen(local(e));
    if (d.part === "point") {
      setLive(movePoint(path, d.index, e.shiftKey ? constrain45(d.start, at) : at));
    } else {
      setLive(moveHandle(path, d.index, d.part, at, e.altKey));
    }
  };

  const up = (e: ReactPointerEvent<SVGElement>) => {
    const d = drag.current;
    drag.current = null;
    if (d?.moved && live) onCommit(live);
    // Double-clic sur un point (deux relâchements sans glisser) : lisse ou coin.
    if (d && !d.moved && d.part === "point") {
      const last = lastClick.current;
      if (last && last.index === d.index && e.timeStamp - last.at < 400) {
        lastClick.current = null;
        onCommit(togglePoint(path, d.index));
      } else {
        lastClick.current = { index: d.index, at: e.timeStamp };
      }
    }
    setLive(null);
    e.stopPropagation();
  };

  const handlers = { onPointerMove: move, onPointerUp: up, onPointerCancel: up };

  return (
    <svg
      aria-hidden
      className="pointer-events-none absolute inset-0 h-full w-full overflow-visible"
    >
      <path d={screenPath(shown, space)} fill="none" className="stroke-accent" strokeWidth={1} />
      {/* Zone de clic du segment (plus large que le trait) : un point de plus, sans bouger le tracé. */}
      <path
        d={screenPath(shown, space)}
        fill="none"
        stroke="transparent"
        strokeWidth={10}
        className="pointer-events-auto cursor-copy"
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          e.stopPropagation();
          const hit = nearestOnPath(path, local(e), space.toScreen);
          if (hit) onReshape((p) => splitSegment(p, hit.segment, hit.t));
        }}
      >
        <title>{t("pen.segment")}</title>
      </path>
      {shown.points.map((p, i) => {
        const s = space.toScreen(p.position);
        const ends = (["in", "out"] as const)
          .map((side) => {
            const h = side === "in" ? p.inHandle : p.outHandle;
            if (Math.hypot(h.x, h.y) < 1e-6) return null;
            return {
              side,
              at: space.toScreen({ x: p.position.x + h.x, y: p.position.y + h.y }),
            };
          })
          .filter((h) => h !== null);
        return (
          // biome-ignore lint/suspicious/noArrayIndexKey: un point n'a pas d'autre identité que sa place
          <g key={i}>
            {ends.map(({ side, at }) => (
              <g key={side}>
                <line x1={s.x} y1={s.y} x2={at.x} y2={at.y} className="stroke-accent/70" />
                <circle
                  cx={at.x}
                  cy={at.y}
                  r={3.5}
                  className="pointer-events-auto cursor-move fill-viewer-handle stroke-accent"
                  onPointerDown={down(i, side)}
                  {...handlers}
                >
                  <title>{t("pen.handle")}</title>
                </circle>
              </g>
            ))}
            <rect
              x={s.x - 4}
              y={s.y - 4}
              width={8}
              height={8}
              rx={1.5}
              className="pointer-events-auto cursor-move fill-viewer-handle stroke-accent"
              onPointerDown={down(i, "point")}
              {...handlers}
            >
              <title>{t("pen.point")}</title>
            </rect>
          </g>
        );
      })}
    </svg>
  );
}
