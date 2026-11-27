import { type PointerEvent as ReactPointerEvent, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Space } from "../../project/masks";
import type { Point } from "../../project/motion";
import type { EvaluatedPath, PathPoint } from "../../project/shapes";
import { addCorner, closesOn, dragHandle, penStore, screenPath } from "./pen";
import { pastDragThreshold } from "./transformGesture";

/**
 * Plume (0.6) : calque de saisie posé sur tout le viewer tant que `penStore` est actif. Les
 * points sont dans le repère `space` de la cible ; `onFinish` reçoit le tracé (au moins deux
 * points, trois pour un masque) et l'applique en UNE transaction. Échap ou Entrée finit, un clic
 * sur le premier point ferme.
 */
export function PenLayer({
  space,
  hole,
  closedOnly,
  onFinish,
}: {
  space: Space;
  hole: React.RefObject<HTMLDivElement | null>;
  /** Masque : le tracé est toujours fermé, trois points au moins. */
  closedOnly: boolean;
  onFinish: (path: EvaluatedPath) => void;
}) {
  const { t } = useTranslation();
  const [points, setPoints] = useState<PathPoint[]>([]);
  const [cursor, setCursor] = useState<Point | null>(null);
  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  // Lu par l'écouteur de touches, installé une fois.
  const latest = useRef({ points, closedOnly, onFinish });
  latest.current = { points, closedOnly, onFinish };

  const finish = (closed: boolean) => {
    const { points: list, closedOnly: mustClose, onFinish: done } = latest.current;
    const enough = list.length >= (mustClose ? 3 : 2);
    setPoints([]);
    penStore.set(null);
    if (enough) done({ points: list, closed: closed || mustClose });
  };

  // `finish` lit tout par `latest` : l'écouteur, installé une fois, n'a pas à changer.
  // biome-ignore lint/correctness/useExhaustiveDependencies: voir ci-dessus
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" && e.key !== "Enter") return;
      e.preventDefault();
      e.stopPropagation();
      finish(false);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  const local = (e: ReactPointerEvent): Point => {
    const rect = hole.current?.getBoundingClientRect();
    return { x: e.clientX - (rect?.left ?? 0), y: e.clientY - (rect?.top ?? 0) };
  };

  const down = (e: ReactPointerEvent<SVGSVGElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const at = local(e);
    if (closesOn(points, at, space)) {
      finish(true);
      return;
    }
    setPoints(addCorner(points, space.fromScreen(at), e.shiftKey));
    drag.current = { x: e.clientX, y: e.clientY, moved: false };
  };

  const move = (e: ReactPointerEvent<SVGSVGElement>) => {
    const at = local(e);
    setCursor(at);
    const d = drag.current;
    if (!d) return;
    if (!d.moved && !pastDragThreshold(e.clientX - d.x, e.clientY - d.y)) return;
    d.moved = true;
    setPoints((list) => dragHandle(list, space.fromScreen(at), e.shiftKey));
  };

  const up = () => {
    drag.current = null;
  };

  const last = points.at(-1);
  const first = points[0];
  const rubber = last && cursor && !drag.current ? space.toScreen(last.position) : null;
  const firstScreen = first ? space.toScreen(first.position) : null;
  const handleEnds = last
    ? [last.inHandle, last.outHandle]
        .filter((h) => Math.hypot(h.x, h.y) > 1e-6)
        .map((h) => space.toScreen({ x: last.position.x + h.x, y: last.position.y + h.y }))
    : [];
  const lastScreen = last ? space.toScreen(last.position) : null;

  return (
    <svg
      role="application"
      aria-label={t("pen.hint")}
      className="absolute inset-0 h-full w-full cursor-crosshair overflow-visible"
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onPointerLeave={() => setCursor(null)}
    >
      <title>{t("pen.hint")}</title>
      {points.length > 1 && (
        <path
          d={screenPath({ points, closed: false }, space)}
          fill="none"
          className="stroke-accent"
          strokeWidth={1.5}
        />
      )}
      {rubber && cursor && (
        <line
          x1={rubber.x}
          y1={rubber.y}
          x2={cursor.x}
          y2={cursor.y}
          className="stroke-accent/60"
          strokeDasharray="4 3"
        />
      )}
      {lastScreen &&
        handleEnds.map((h) => (
          <g key={`${h.x}:${h.y}`}>
            <line
              x1={lastScreen.x}
              y1={lastScreen.y}
              x2={h.x}
              y2={h.y}
              className="stroke-accent/70"
            />
            <circle cx={h.x} cy={h.y} r={3} className="fill-viewer-handle stroke-accent" />
          </g>
        ))}
      {points.map((p, i) => {
        const s = space.toScreen(p.position);
        const closing = i === 0 && points.length > 1;
        return (
          <rect
            // biome-ignore lint/suspicious/noArrayIndexKey: un point n'a pas d'autre identité que sa place
            key={i}
            x={s.x - (closing ? 4.5 : 3.5)}
            y={s.y - (closing ? 4.5 : 3.5)}
            width={closing ? 9 : 7}
            height={closing ? 9 : 7}
            rx={1.5}
            className="fill-viewer-handle stroke-accent"
          />
        );
      })}
      {firstScreen && cursor && points.length > 1 && closesOn(points, cursor, space) && (
        <circle cx={firstScreen.x} cy={firstScreen.y} r={8} fill="none" className="stroke-accent" />
      )}
    </svg>
  );
}
