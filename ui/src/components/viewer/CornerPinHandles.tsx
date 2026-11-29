import { type PointerEvent as ReactPointerEvent, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { type ClipEffect, commands } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { run } from "../../project/dispatch";
import type { Space } from "../../project/masks";
import type { Layer } from "../ai/pick/viewerPick";
import { cornerOffsets, cornerPinCommands, cornerScreenPoints, dragCorner } from "./cornerPin";
import { pastDragThreshold } from "./transformGesture";

type Drag = { index: number; startX: number; startY: number; start: number[]; moved: boolean };

/**
 * Les quatre coins de l'effet « coins » d'un calque (0.6.4) : quatre poignées reliées par le
 * contour du quadrilatère. Glisser un poignée règle les deux paramètres de son coin ; chacun est
 * une keyframe s'il est animé (auto-key), une valeur fixe sinon. Aperçu pendant le geste par
 * `show_in_viewer`, puis UNE transaction au relâchement ; Échap abandonne. Aucun ressort.
 */
export function CornerPinHandles({
  layer,
  effect,
  space,
  local,
  hole,
}: {
  layer: Layer;
  effect: ClipEffect;
  space: Space;
  /** Instant dans le clip (flicks). */
  local: number;
  hole: React.RefObject<HTMLDivElement | null>;
}) {
  const { t } = useTranslation();
  const drag = useRef<Drag | null>(null);
  const frame = useRef(0);
  const [live, setLive] = useState<number[] | null>(null);
  const offsets = live ?? cornerOffsets(effect, local);
  const points = cornerScreenPoints(space, layer.base, layer.fit, offsets);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || !drag.current) return;
      e.preventDefault();
      e.stopPropagation();
      drag.current = null;
      cancelAnimationFrame(frame.current);
      setLive(null);
      void commands.showInViewer(null).catch(reportIpcError);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  const down = (index: number) => (e: ReactPointerEvent<SVGElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = {
      index,
      startX: e.clientX,
      startY: e.clientY,
      start: cornerOffsets(effect, local),
      moved: false,
    };
  };

  const move = (e: ReactPointerEvent<SVGElement>) => {
    const d = drag.current;
    if (!d) return;
    if (!d.moved && !pastDragThreshold(e.clientX - d.startX, e.clientY - d.startY)) return;
    d.moved = true;
    const rect = hole.current?.getBoundingClientRect();
    const at = { x: e.clientX - (rect?.left ?? 0), y: e.clientY - (rect?.top ?? 0) };
    const next = dragCorner(space, layer.base, layer.fit, d.start, d.index, at);
    setLive(next);
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => {
      const list = cornerPinCommands(layer.clip, effect, local, d.start, next);
      void commands
        .showInViewer(list.length > 0 ? { label: "", origin: "user", commands: list } : null)
        .catch(reportIpcError);
    });
  };

  const up = (e: ReactPointerEvent<SVGElement>) => {
    const d = drag.current;
    drag.current = null;
    cancelAnimationFrame(frame.current);
    e.stopPropagation();
    if (!d?.moved || !live) {
      setLive(null);
      return;
    }
    const list = cornerPinCommands(layer.clip, effect, local, d.start, live);
    setLive(null);
    if (list.length > 0) void run("history.cornerPin", list);
    else void commands.showInViewer(null).catch(reportIpcError);
  };

  const outline = points.map((p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(" ");
  return (
    <svg
      aria-hidden
      className="pointer-events-none absolute inset-0 h-full w-full overflow-visible"
    >
      <polygon points={outline} fill="none" className="stroke-accent" strokeWidth={1} />
      {points.map((p, i) => (
        <rect
          // biome-ignore lint/suspicious/noArrayIndexKey: un coin n'a pas d'autre identité que sa place
          key={i}
          x={p.x - 5}
          y={p.y - 5}
          width={10}
          height={10}
          rx={2}
          className="pointer-events-auto cursor-move fill-viewer-handle stroke-accent"
          onPointerDown={down(i)}
          onPointerMove={move}
          onPointerUp={up}
          onPointerCancel={up}
        >
          <title>{t("viewer.cornerPin")}</title>
        </rect>
      ))}
    </svg>
  );
}
