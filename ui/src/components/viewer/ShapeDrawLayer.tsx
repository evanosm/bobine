import { type PointerEvent as ReactPointerEvent, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { tk } from "../../i18n";
import type { Space } from "../../project/masks";
import { bigEnough, type Drawn, drawnPath, drawnShape } from "../../project/maskTools";
import type { Point } from "../../project/motion";
import type { ShapeKind } from "../../project/shapes";
import { chooseTool, screenPath } from "./pen";

/**
 * Outil de forme de la barre du viewer (rectangle, ellipse, polygone, étoile) : calque de saisie
 * posé sur tout le viewer. Un glisser tire la forme dans le repère `space` de la cible (le calque
 * choisi pour un masque, le cadre pour une forme), montrée en direct ; `onFinish` l'applique au
 * relâchement en UNE transaction. Maj : côtés égaux, Alt : depuis le centre ; Échap annule le
 * glisser, ou range l'outil s'il n'y en a pas.
 */
export function ShapeDrawLayer({
  kind,
  space,
  hole,
  onFinish,
  onCancel,
}: {
  kind: ShapeKind;
  space: Space;
  hole: React.RefObject<HTMLDivElement | null>;
  onFinish: (drawn: Drawn) => void;
  /** Échap sans glisser en cours ; par défaut, range l'outil de forme. */
  onCancel?: () => void;
}) {
  const { t } = useTranslation();
  const start = useRef<Point | null>(null);
  const [drawn, setDrawn] = useState<Drawn | null>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      if (start.current) {
        start.current = null;
        setDrawn(null);
      } else {
        if (onCancel) onCancel();
        else chooseTool("select");
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onCancel]);

  const local = (e: ReactPointerEvent): Point => {
    const rect = hole.current?.getBoundingClientRect();
    return space.fromScreen({ x: e.clientX - (rect?.left ?? 0), y: e.clientY - (rect?.top ?? 0) });
  };

  const down = (e: ReactPointerEvent<SVGSVGElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    start.current = local(e);
    setDrawn(null);
  };

  const move = (e: ReactPointerEvent<SVGSVGElement>) => {
    const from = start.current;
    if (!from) return;
    setDrawn(drawnShape(kind, from, local(e), { shift: e.shiftKey, alt: e.altKey }));
  };

  const up = (e: ReactPointerEvent<SVGSVGElement>) => {
    const from = start.current;
    start.current = null;
    setDrawn(null);
    if (!from) return;
    const last = drawnShape(kind, from, local(e), { shift: e.shiftKey, alt: e.altKey });
    if (bigEnough(last)) onFinish(last);
  };

  const label = tk(`viewer.tools.${kind}`);
  return (
    <svg
      role="application"
      aria-label={label}
      className="absolute inset-0 h-full w-full cursor-crosshair overflow-visible"
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={() => {
        start.current = null;
        setDrawn(null);
      }}
    >
      <title>{t("viewer.tools.title")}</title>
      {drawn && bigEnough(drawn) && (
        <path
          d={screenPath(drawnPath(drawn), space)}
          fill="none"
          className="stroke-accent"
          strokeWidth={1.5}
        />
      )}
    </svg>
  );
}
