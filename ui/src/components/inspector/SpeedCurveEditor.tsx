import { type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Clip, Keyframe } from "../../bindings";
import { rateLabel } from "../../project/clipTiming";
import { quantizedSeconds, usePlayheadSelector } from "../../project/playhead";
import { previewSpeedCurve, setSpeedKeyframes } from "../../project/retouch";
import { sampleSpeed, speedFromHeight, speedHeight } from "../../project/speedCurves";
import { FLICKS_PER_SECOND, secondsToFlicks } from "../../time";
import { clampKeyTime, easingFromHandle, type GraphKey, handlesOf } from "../keyframes/graphModel";

/**
 * Courbe de vitesse d'un clip (E1), comme l'éditeur de courbes des keyframes : la vitesse le
 * long du clip (échelle logarithmique, 100 % au milieu), des points déplaçables (Maj garde
 * l'instant), les poignées d'un segment adouci, double-clic pour ajouter un point, Suppr pour
 * l'enlever. Aperçu dans le viewer pendant le geste, UNE transaction au relâchement : la durée
 * du clip suit alors la courbe.
 */

const HEIGHT = 132;
const PAD = { left: 8, right: 8, top: 10, bottom: 10 };
const MIN_KEYS = 2;
const MAX_KEYS = 64;

type Drag =
  | { kind: "key"; index: number; time: number; value: number }
  | { kind: "handle"; index: number; which: 1 | 2; time: number; value: number };

function useWidth(ref: React.RefObject<HTMLElement | null>): number {
  const [width, setWidth] = useState(240);
  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setWidth(Math.max(120, entry.contentRect.width));
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [ref]);
  return width;
}

function keysOf(clip: Clip): GraphKey[] {
  const speed = clip.props.speed;
  if (speed?.type !== "curve") return [];
  return speed.keyframes.map((k) => ({ time: k.time, value: k.value ?? 1, easing: k.easing }));
}

export function SpeedCurveEditor({
  clip,
  clipIds,
  ripple,
  fps,
}: {
  clip: Clip;
  /** Clips modifiés ensemble (la sélection). */
  clipIds: string[];
  ripple: boolean;
  fps: { num: number; den: number };
}) {
  const { t, i18n } = useTranslation();
  const box = useRef<HTMLDivElement>(null);
  const width = useWidth(box);
  const [drag, setDrag] = useState<Drag | null>(null);
  // Geste validé, montré jusqu'au retour du projet : la courbe ne revient pas en arrière.
  const [settling, setSettling] = useState<GraphKey[] | null>(null);
  const keys = keysOf(clip);
  const keysKey = JSON.stringify(keys);
  // biome-ignore lint/correctness/useExhaustiveDependencies: le projet à jour remplace l'attente
  useEffect(() => setSettling(null), [keysKey]);
  const frame = Math.round((FLICKS_PER_SECOND * fps.den) / fps.num);
  const seconds = usePlayheadSelector((s) => quantizedSeconds(s, 30));
  const playhead = secondsToFlicks(seconds) - clip.timeline_start;

  const span = Math.max(clip.duration, keys[keys.length - 1]?.time ?? 0, 1);
  const innerW = width - PAD.left - PAD.right;
  const innerH = HEIGHT - PAD.top - PAD.bottom;
  const x = (time: number) => PAD.left + (time / span) * innerW;
  const y = (value: number) => PAD.top + (1 - speedHeight(value)) * innerH;
  const toData = (clientX: number, clientY: number): [number, number] => {
    const rect = box.current?.getBoundingClientRect();
    if (!rect) return [0, 1];
    return [
      ((clientX - rect.left - PAD.left) / innerW) * span,
      speedFromHeight(1 - (clientY - rect.top - PAD.top) / innerH),
    ];
  };

  /** Les points avec le geste en cours appliqué (ce que l'écran montre). */
  const withDrag = (d: Drag | null): GraphKey[] => {
    const shown = (settling ?? keys).map((k) => ({ ...k }));
    if (!d) return shown;
    const k = shown[d.index];
    const next = shown[d.index + 1];
    if (d.kind === "key" && k) {
      k.time = d.time;
      k.value = d.value;
    }
    if (d.kind === "handle" && k && next)
      k.easing = easingFromHandle(k, next, d.which, d.time, d.value);
    return shown;
  };
  const shown = withDrag(drag);

  const asKeyframes = (list: GraphKey[]): Keyframe<number>[] =>
    list.map((k) => ({
      time: Math.round(k.time),
      value: Math.round(k.value * 1000) / 1000,
      easing: k.easing,
    }));

  const previewFrame = useRef(0);
  const preview = (list: GraphKey[] | null) => {
    cancelAnimationFrame(previewFrame.current);
    previewFrame.current = requestAnimationFrame(() => {
      previewSpeedCurve(clipIds, list ? { keyframes: asKeyframes(list) } : null, ripple);
    });
  };
  const commit = (list: GraphKey[]) => {
    cancelAnimationFrame(previewFrame.current);
    previewSpeedCurve(clipIds, null, ripple);
    setSettling(list);
    void setSpeedKeyframes(clipIds, asKeyframes(list), ripple).then((ok) => {
      if (!ok) setSettling(null);
    });
  };

  const startKey = (index: number) => (e: PointerEvent<SVGElement>) => {
    const key = shown[index];
    if (!key || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    setDrag({ kind: "key", index, time: key.time, value: key.value });
  };
  const startHandle =
    (index: number, which: 1 | 2, at: [number, number]) => (e: PointerEvent<SVGElement>) => {
      if (e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      setDrag({ kind: "handle", index, which, time: at[0], value: at[1] });
    };
  const onMove = (e: PointerEvent<SVGElement>) => {
    if (!drag) return;
    const [time, value] = toData(e.clientX, e.clientY);
    const next: Drag =
      drag.kind === "key"
        ? {
            ...drag,
            // Maj : la vitesse seulement (l'instant ne bouge pas).
            time: e.shiftKey
              ? (keys[drag.index]?.time ?? drag.time)
              : clampKeyTime(keys, drag.index, time, frame, span),
            value,
          }
        : { ...drag, time, value };
    setDrag(next);
    preview(withDrag(next));
  };
  const onUp = () => {
    if (drag) commit(withDrag(drag));
    setDrag(null);
  };

  /** Double-clic sur la courbe : un point de plus, à la vitesse de cet instant. */
  const addAt = (e: React.MouseEvent<SVGElement>) => {
    if (keys.length >= MAX_KEYS) return;
    const [time] = toData(e.clientX, e.clientY);
    const at = Math.min(span, Math.max(0, Math.round(time / frame) * frame));
    if (keys.some((k) => Math.abs(k.time - at) < frame)) return;
    const curve = sampleSpeed(keys, 32);
    const near = curve.reduce((best, p) =>
      Math.abs(p[0] - at) < Math.abs(best[0] - at) ? p : best,
    );
    const index = keys.findIndex((k) => k.time > at);
    const list = keys.map((k) => ({ ...k }));
    const easing = keys[Math.max(0, index - 1)]?.easing ?? { type: "ease_in_out" as const };
    list.splice(index < 0 ? list.length : index, 0, { time: at, value: near[1], easing });
    commit(list);
  };

  /** Clavier sur un point : ←/→ une image, ↑/↓ 5 % (Maj : 25 %), Suppr l'enlève. */
  const onKey = (index: number) => (e: KeyboardEvent<SVGElement>) => {
    const key = keys[index];
    if (!key) return;
    let list: GraphKey[] | null = null;
    if ((e.key === "Delete" || e.key === "Backspace") && keys.length > MIN_KEYS) {
      list = keys.filter((_, i) => i !== index);
    } else if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      const dir = e.key === "ArrowLeft" ? -1 : 1;
      const time = clampKeyTime(keys, index, key.time + dir * frame, frame, span);
      list = keys.map((k, i) => (i === index ? { ...k, time } : k));
    } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      const step = (e.shiftKey ? 0.25 : 0.05) * (e.key === "ArrowUp" ? 1 : -1);
      const value = Math.min(10, Math.max(0.1, key.value + step));
      list = keys.map((k, i) => (i === index ? { ...k, value } : k));
    }
    if (!list) return;
    e.preventDefault();
    e.stopPropagation();
    commit(list);
  };

  const path = sampleSpeed(shown, 32)
    .map(([tm, v], i) => `${i === 0 ? "M" : "L"}${x(tm).toFixed(1)},${y(v).toFixed(1)}`)
    .join(" ");
  const label = (v: number) => rateLabel(Math.round(v * 100) / 100, i18n.language);

  return (
    <div ref={box} className="relative w-full">
      <svg
        width={width}
        height={HEIGHT}
        role="img"
        aria-label={t("speed.curve")}
        className="block rounded-md bg-bg"
        onPointerMove={onMove}
        onPointerUp={onUp}
        onPointerCancel={onUp}
        onDoubleClick={addAt}
      >
        {/* Repères : 100 % au milieu, 10 % et 1 000 % aux bords. */}
        <line
          x1={PAD.left}
          x2={width - PAD.right}
          y1={y(1)}
          y2={y(1)}
          strokeDasharray="3 3"
          className="stroke-border"
        />
        <text x={PAD.left + 2} y={y(1) - 3} className="fill-fg-subtle text-[10px]">
          {label(1)}
        </text>
        {playhead >= 0 && playhead <= span && (
          <line
            x1={x(playhead)}
            x2={x(playhead)}
            y1={PAD.top}
            y2={HEIGHT - PAD.bottom}
            className="stroke-accent opacity-50"
          />
        )}
        <path d={path} fill="none" className="stroke-accent" strokeWidth={1.5} />
        {shown.slice(0, -1).map((a, index) => {
          const b = shown[index + 1];
          const h = b ? handlesOf(a, b) : null;
          if (!h || !b) return null;
          return (
            // biome-ignore lint/suspicious/noArrayIndexKey: un segment par rang de point
            <g key={`h${index}`}>
              {([1, 2] as const).map((which) => {
                const p = which === 1 ? h.p1 : h.p2;
                const anchor = which === 1 ? a : b;
                return (
                  <g key={which}>
                    <line
                      x1={x(anchor.time)}
                      y1={y(anchor.value)}
                      x2={x(p[0])}
                      y2={y(p[1])}
                      className="stroke-fg-subtle"
                    />
                    <circle
                      cx={x(p[0])}
                      cy={y(p[1])}
                      r={3.5}
                      className="pointer-events-none fill-surface-raised stroke-accent"
                    />
                    <circle
                      cx={x(p[0])}
                      cy={y(p[1])}
                      r={10}
                      aria-label={t("keyframes.graph.handle")}
                      className="cursor-grab fill-transparent active:cursor-grabbing"
                      onPointerDown={startHandle(index, which, p)}
                    />
                  </g>
                );
              })}
            </g>
          );
        })}
        {shown.map((k, index) => {
          const active = drag?.kind === "key" && drag.index === index;
          return (
            // biome-ignore lint/suspicious/noArrayIndexKey: le point garde son rang pendant un geste (capture du pointeur)
            <g key={index}>
              <rect
                x={x(k.time) - 4}
                y={y(k.value) - 4}
                width={8}
                height={8}
                transform={`rotate(45 ${x(k.time)} ${y(k.value)})`}
                className={`pointer-events-none ${active ? "fill-accent" : "fill-fg"}`}
              />
              <circle
                cx={x(k.time)}
                cy={y(k.value)}
                r={11}
                tabIndex={0}
                role="slider"
                aria-valuenow={k.value}
                aria-valuetext={label(k.value)}
                aria-valuemin={0.1}
                aria-valuemax={10}
                aria-label={t("speed.point", {
                  time: (k.time / FLICKS_PER_SECOND).toFixed(2),
                  value: label(k.value),
                })}
                className="cursor-grab fill-transparent outline-none focus-visible:stroke-accent active:cursor-grabbing"
                onPointerDown={startKey(index)}
                onKeyDown={onKey(index)}
              >
                <title>{t("speed.pointHint")}</title>
              </circle>
            </g>
          );
        })}
      </svg>
      {drag?.kind === "key" && (
        <span
          className="pointer-events-none absolute top-1 right-2 rounded-sm bg-surface-raised px-1 text-2xs tabular text-fg"
          aria-hidden
        >
          {label(drag.value)}
        </span>
      )}
    </div>
  );
}
