import { type PointerEvent, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Easing } from "../../bindings";
import { asBezier, type Bezier } from "../../project/easings";
import { NumberField } from "../ui/NumberField";
import { curvePath, curvePoint, useBall, Y_MAX, Y_MIN } from "./EasingCurve";

/**
 * Éditeur cubic-bezier (V5, niveau 3) : un carré avec deux poignées, la saisie des 4 nombres,
 * et l'aperçu par une bille et par la vraie valeur (`valueAt`). Le dépassement est permis :
 * y peut sortir de [0, 1], x reste dans [0, 1] (sinon la courbe reviendrait dans le temps).
 * Rien n'est envoyé pendant le glissement : une transaction au relâchement.
 */
export function CurveEditor({
  easing,
  onCommit,
  size = 200,
  valueAt,
}: {
  easing: Easing;
  onCommit: (easing: Easing) => void;
  size?: number;
  /** Valeur réelle de la propriété à la progression `p` (texte affiché sous la courbe). */
  valueAt?: ((p: number) => string) | undefined;
}) {
  const { t } = useTranslation();
  const start = asBezier(easing) ?? { x1: 0.42, y1: 0, x2: 0.58, y2: 1 };
  const [draft, setDraft] = useState<Bezier | null>(null);
  const shown = draft ?? start;
  const shownEasing: Easing = { type: "bezier", ...shown };
  const svg = useRef<SVGSVGElement>(null);
  const grabbed = useRef<1 | 2 | null>(null);
  const [hover, setHover] = useState(false);
  const [readout, setReadout] = useState<string | null>(null);
  const pad = 14;
  const w = size;
  const h = size;
  const ball = useBall(shownEasing, hover, { w, h, pad }, (v) =>
    setReadout(valueAt ? valueAt(v) : null),
  );

  const toCurve = (clientX: number, clientY: number) => {
    const box = svg.current?.getBoundingClientRect();
    if (!box) return { x: 0, y: 0 };
    const x = (clientX - box.left - pad) / (box.width - 2 * pad);
    const k = 1 - (clientY - box.top - pad) / (box.height - 2 * pad);
    const round = (v: number) => Math.round(v * 100) / 100;
    return {
      x: round(Math.min(1, Math.max(0, x))),
      y: round(Math.min(Y_MAX, Math.max(Y_MIN, Y_MIN + k * (Y_MAX - Y_MIN)))),
    };
  };

  const onDown = (handle: 1 | 2) => (e: PointerEvent<SVGCircleElement>) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    grabbed.current = handle;
    setDraft(shown);
  };
  const onMove = (e: PointerEvent<SVGCircleElement>) => {
    const handle = grabbed.current;
    if (!handle) return;
    const p = toCurve(e.clientX, e.clientY);
    setDraft((d) => {
      const base = d ?? shown;
      return handle === 1 ? { ...base, x1: p.x, y1: p.y } : { ...base, x2: p.x, y2: p.y };
    });
  };
  const onUp = () => {
    grabbed.current = null;
    if (draft) onCommit({ type: "bezier", ...draft });
    setDraft(null);
  };

  const p0 = curvePoint(0, 0, w, h, pad);
  const p3 = curvePoint(1, 1, w, h, pad);
  const c1 = curvePoint(shown.x1, shown.y1, w, h, pad);
  const c2 = curvePoint(shown.x2, shown.y2, w, h, pad);
  const field = (key: keyof Bezier, label: string, min: number, max: number) => (
    <NumberField
      label={label}
      value={shown[key]}
      unit=""
      step={0.01}
      precision={2}
      min={min}
      max={max}
      defaultValue={start[key]}
      onCommit={(v) => onCommit({ type: "bezier", ...shown, [key]: v })}
    />
  );

  return (
    <div className="flex flex-col gap-2">
      <svg
        ref={svg}
        width={w}
        height={h}
        viewBox={`0 0 ${w} ${h}`}
        role="img"
        aria-label={t("easings.curveEditor")}
        className="self-center rounded-md bg-bg"
        onPointerEnter={() => setHover(true)}
        onPointerLeave={() => setHover(false)}
      >
        {/* Cadre [0, 1] : en dehors, c'est le dépassement. */}
        <rect
          x={p0.x}
          y={p3.y}
          width={p3.x - p0.x}
          height={p0.y - p3.y}
          className="fill-none stroke-border-strong"
          strokeDasharray="3 3"
        />
        <line x1={p0.x} y1={p0.y} x2={c1.x} y2={c1.y} className="stroke-fg-subtle" />
        <line x1={p3.x} y1={p3.y} x2={c2.x} y2={c2.y} className="stroke-fg-subtle" />
        <path
          d={curvePath(shownEasing, w, h, pad)}
          className="fill-none stroke-accent"
          strokeWidth={2}
        />
        <circle ref={ball} r={4} className="fill-fg" />
        {([1, 2] as const).map((handle) => {
          const c = handle === 1 ? c1 : c2;
          return (
            <g key={handle}>
              <circle
                cx={c.x}
                cy={c.y}
                r={6}
                className="pointer-events-none fill-surface-raised stroke-accent"
                strokeWidth={2}
              />
              {/* Zone de prise de 24 px autour de la poignée de 12 px (cible facile au trackpad). */}
              <circle
                cx={c.x}
                cy={c.y}
                r={12}
                tabIndex={-1}
                aria-label={t(handle === 1 ? "easings.handle1" : "easings.handle2")}
                className="cursor-grab fill-transparent active:cursor-grabbing"
                onPointerDown={onDown(handle)}
                onPointerMove={onMove}
                onPointerUp={onUp}
                onPointerCancel={onUp}
              />
            </g>
          );
        })}
      </svg>
      <p className="tabular h-4 text-center text-2xs text-fg-muted" aria-live="off">
        {hover && readout}
      </p>
      <div className="flex flex-col">
        {field("x1", "x1", 0, 1)}
        {field("y1", "y1", -2, 3)}
        {field("x2", "x2", 0, 1)}
        {field("y2", "y2", -2, 3)}
      </div>
    </div>
  );
}
