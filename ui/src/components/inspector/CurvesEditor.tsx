import { type PointerEvent as ReactPointerEvent, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ClipEffect, EffectParamInfo } from "../../bindings";
import { CURVE_CHANNELS, type CurveChannel, curveKey, curvePath } from "../../project/curves";
import { Segmented } from "../ui/Segmented";

/** Taille du dessin (unités du `viewBox`, mis à la largeur de la colonne). */
const WIDTH = 240;
const HEIGHT = 150;

/**
 * Éditeur de courbes (FX-3) : la courbe choisie (maître, rouge, vert, bleu) et ses 5 points, que
 * l'on monte ou descend. Un geste = une transaction (au relâchement). Un point animé ne se glisse
 * pas ici : ses keyframes se règlent dans « Avancé ».
 */
export function CurvesEditor({
  effect,
  params,
  frozen,
  onCommit,
}: {
  effect: ClipEffect;
  params: EffectParamInfo[];
  frozen: boolean;
  onCommit: (values: Record<string, number>) => void;
}) {
  const { t } = useTranslation();
  const [channel, setChannel] = useState<CurveChannel>("m");
  const [drag, setDrag] = useState<{ index: number; value: number } | null>(null);
  const svg = useRef<SVGSVGElement>(null);

  const pointValue = (key: string) => {
    const anim = effect.params[key];
    if (anim?.type === "static" && anim.value != null) return anim.value;
    return params.find((p) => p.key === key)?.default ?? 0;
  };
  const animated = (key: string) => effect.params[key]?.type === "keyframed";
  const points = [0, 1, 2, 3, 4].map((i) =>
    drag?.index === i ? drag.value : pointValue(curveKey(channel, i)),
  );

  const valueAt = (clientY: number) => {
    const box = svg.current?.getBoundingClientRect();
    if (!box || box.height === 0) return 0;
    return Math.min(Math.max(1 - (clientY - box.top) / box.height, 0), 1);
  };

  const onPointerDown = (index: number) => (e: ReactPointerEvent<SVGCircleElement>) => {
    if (frozen || animated(curveKey(channel, index)) || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    setDrag({ index, value: valueAt(e.clientY) });
  };
  const onPointerMove = (e: ReactPointerEvent<SVGCircleElement>) => {
    if (drag) setDrag({ index: drag.index, value: valueAt(e.clientY) });
  };
  const onPointerUp = () => {
    if (!drag) return;
    const value = Math.round(drag.value * 1000) / 1000;
    setDrag(null);
    onCommit({ [curveKey(channel, drag.index)]: value });
  };

  return (
    <div className="flex flex-col gap-2 pb-2">
      <Segmented
        size="sm"
        label={t("effects.curves.channel")}
        value={channel}
        onChange={setChannel}
        options={CURVE_CHANNELS.map((c) => ({ value: c, label: t(`effects.curves.${c}`) }))}
      />
      <svg
        ref={svg}
        viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
        className="w-full touch-none rounded-md bg-field"
        role="img"
        aria-label={t("effects.kinds.curves")}
      >
        {[1, 2, 3].map((q) => (
          <g key={q} stroke="var(--color-border)" strokeWidth={1}>
            <line x1={(q * WIDTH) / 4} y1={0} x2={(q * WIDTH) / 4} y2={HEIGHT} />
            <line x1={0} y1={(q * HEIGHT) / 4} x2={WIDTH} y2={(q * HEIGHT) / 4} />
          </g>
        ))}
        <path
          d={curvePath(points, WIDTH, HEIGHT)}
          fill="none"
          stroke="var(--color-accent)"
          strokeWidth={2}
        />
        {points.map((y, i) => (
          <circle
            // biome-ignore lint/suspicious/noArrayIndexKey: les 5 points ont une place fixe
            key={i}
            cx={(i * WIDTH) / 4}
            cy={(1 - y) * HEIGHT}
            r={6}
            fill="var(--color-surface-raised)"
            stroke="var(--color-accent)"
            strokeWidth={2}
            className={frozen || animated(curveKey(channel, i)) ? "opacity-50" : "cursor-ns-resize"}
            onPointerDown={onPointerDown(i)}
            onPointerMove={onPointerMove}
            onPointerUp={onPointerUp}
            onPointerCancel={() => setDrag(null)}
          />
        ))}
      </svg>
    </div>
  );
}
