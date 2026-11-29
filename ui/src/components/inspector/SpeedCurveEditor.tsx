import { type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Clip, Keyframe } from "../../bindings";
import { rateLabel } from "../../project/clipTiming";
import { quantizedSeconds, usePlayheadSelector } from "../../project/playhead";
import {
  pinSpeedFrame,
  previewSpeedCurve,
  previewSpeedPin,
  setSpeedKeyframes,
  unpinSpeedFrame,
} from "../../project/retouch";
import { sampleSpeed, speedFromHeight, speedHeight } from "../../project/speedCurves";
import { useSequence } from "../../project/useProject";
import { FLICKS_PER_SECOND, secondsToFlicks } from "../../time";
import { clampKeyTime, easingFromHandle, type GraphKey, handlesOf } from "../keyframes/graphModel";

/**
 * Courbe de vitesse d'un clip (E1), comme l'éditeur de courbes des keyframes : la vitesse le
 * long du clip (échelle logarithmique, 100 % au milieu), des points déplaçables (Maj garde
 * l'instant), les poignées d'un segment adouci, double-clic pour ajouter un point, Suppr pour
 * l'enlever. Aperçu dans le viewer pendant le geste, UNE transaction au relâchement (durée
 * gardée ou non selon `keepDurationStore`). 0.6.5 : points aimantés à la tête de lecture et aux
 * repères ; une image calée (épingle) ne se déplace qu'en temps, par `PinSpeedFrame`.
 */

const HEIGHT = 132;
const PAD = { left: 8, right: 8, top: 10, bottom: 10 };
const MIN_KEYS = 2;
const MAX_KEYS = 64;
/** Distance (px) à laquelle un point s'aimante à la tête de lecture ou à un repère. */
const SNAP_PX = 6;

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

/**
 * Points de la courbe. Une vitesse constante se montre en ligne plate (deux points adoucis) :
 * le premier geste la change en courbe, comme une rampe tirée sur le clip dans Resolve.
 */
export function keysOf(clip: Clip): GraphKey[] {
  const speed = clip.props.speed ?? { type: "constant" as const, rate: 1 };
  if (speed.type === "curve")
    return speed.keyframes.map((k) => ({ time: k.time, value: k.value ?? 1, easing: k.easing }));
  if (speed.type === "freeze") return [];
  const value = speed.rate ?? 1;
  const easing = { type: "ease_in_out" as const };
  return [
    { time: 0, value, easing },
    { time: clip.duration, value, easing },
  ];
}

export function SpeedCurveEditor({
  clip,
  clipIds,
  ripple,
  fps,
  height = HEIGHT,
  pointLabels = false,
}: {
  clip: Clip;
  /** Clips modifiés ensemble (la sélection). */
  clipIds: string[];
  ripple: boolean;
  fps: { num: number; den: number };
  /** Hauteur du graphe (132 dans l'Inspector, moins sur la timeline). */
  height?: number;
  /** Pourcentage écrit au-dessus de chaque point (sur la timeline, comme Resolve). */
  pointLabels?: boolean;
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
  const sequence = useSequence();
  const pins = clip.props.speed?.type === "curve" ? (clip.props.speed.pins ?? []) : [];
  const [pinDrag, setPinDrag] = useState<{ from: number; to: number } | null>(null);

  // Le graphe fait toujours la largeur du clip (0.6.5) : un point au-delà de la fin est hors champ.
  const span = Math.max(clip.duration, 1);
  // Repères de la séquence sur le clip : on y pose les points et les images calées.
  const marks = (sequence?.markers ?? [])
    .map((m) => m.time - clip.timeline_start)
    .filter((time) => time > 0 && time < span);
  const snapTime = (time: number) => {
    const reach = (SNAP_PX / Math.max(1, width - PAD.left - PAD.right)) * span;
    const near = [playhead, ...marks]
      .filter((target) => Math.abs(target - time) <= reach)
      .sort((a, b) => Math.abs(a - time) - Math.abs(b - time))[0];
    return near ?? time;
  };
  const innerW = width - PAD.left - PAD.right;
  const innerH = height - PAD.top - PAD.bottom;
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

  const isPin = (time: number) => pins.includes(time);
  /** Une image calée ne quitte pas l'intervalle entre ses voisines calées (ni le clip). */
  const pinRoom = (from: number): [number, number] => {
    const before = pins.filter((p) => p < from);
    const after = pins.filter((p) => p > from);
    return [(before[before.length - 1] ?? 0) + frame, (after[0] ?? span) - frame];
  };

  const startKey = (index: number) => (e: PointerEvent<SVGElement>) => {
    const key = shown[index];
    if (!key || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    if (isPin(key.time)) {
      setPinDrag({ from: key.time, to: key.time });
      return;
    }
    setDrag({ kind: "key", index, time: key.time, value: key.value });
  };
  const startHandle =
    (index: number, which: 1 | 2, at: [number, number]) => (e: PointerEvent<SVGElement>) => {
      if (e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      setDrag({ kind: "handle", index, which, time: at[0], value: at[1] });
    };
  const onMove = (e: PointerEvent<SVGElement>) => {
    if (pinDrag) {
      const [time] = toData(e.clientX, e.clientY);
      const [low, high] = pinRoom(pinDrag.from);
      const to = Math.round(Math.min(high, Math.max(low, snapTime(time))));
      if (to === pinDrag.to) return;
      setPinDrag({ ...pinDrag, to });
      cancelAnimationFrame(previewFrame.current);
      previewFrame.current = requestAnimationFrame(() =>
        previewSpeedPin(clip.id, {
          frameAt: clip.timeline_start + pinDrag.from,
          to: clip.timeline_start + to,
        }),
      );
      return;
    }
    if (!drag) return;
    const [time, value] = toData(e.clientX, e.clientY);
    const next: Drag =
      drag.kind === "key"
        ? {
            ...drag,
            // Maj : la vitesse seulement (l'instant ne bouge pas).
            time: e.shiftKey
              ? (keys[drag.index]?.time ?? drag.time)
              : clampKeyTime(keys, drag.index, snapTime(time), frame, span),
            value,
          }
        : { ...drag, time, value };
    setDrag(next);
    preview(withDrag(next));
  };
  const onUp = () => {
    if (pinDrag) {
      cancelAnimationFrame(previewFrame.current);
      previewSpeedPin(clip.id, null);
      if (pinDrag.to !== pinDrag.from)
        void pinSpeedFrame(
          clip.id,
          clip.timeline_start + pinDrag.from,
          clip.timeline_start + pinDrag.to,
        );
      setPinDrag(null);
      return;
    }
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
    if (isPin(key.time)) {
      // Image calée : Suppr la libère, ←/→ la déplacent d'une image.
      const dir = e.key === "ArrowLeft" ? -1 : e.key === "ArrowRight" ? 1 : 0;
      const [low, high] = pinRoom(key.time);
      if (e.key === "Delete" || e.key === "Backspace") {
        unpinSpeedFrame(clip.id, clip.timeline_start + key.time);
      } else if (dir !== 0 && key.time + dir * frame >= low && key.time + dir * frame <= high) {
        void pinSpeedFrame(
          clip.id,
          clip.timeline_start + key.time,
          clip.timeline_start + key.time + dir * frame,
        );
      } else return;
      e.preventDefault();
      e.stopPropagation();
      return;
    }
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
        height={height}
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
        {/* Avec un pourcentage sur chaque point, le repère écrit chevaucherait le premier. */}
        {!pointLabels && (
          <text x={PAD.left + 2} y={y(1) - 3} className="fill-fg-subtle text-[10px]">
            {label(1)}
          </text>
        )}
        {playhead >= 0 && playhead <= span && (
          <line
            x1={x(playhead)}
            x2={x(playhead)}
            y1={PAD.top}
            y2={height - PAD.bottom}
            className="stroke-accent opacity-50"
          />
        )}
        {marks.map((time) => (
          <line
            key={`m${time}`}
            x1={x(time)}
            x2={x(time)}
            y1={PAD.top}
            y2={HEIGHT - PAD.bottom}
            strokeDasharray="2 3"
            className="stroke-fg-subtle"
          />
        ))}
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
          const pinned = isPin(k.time);
          const moving = pinned && pinDrag?.from === k.time;
          const active = moving || (drag?.kind === "key" && drag.index === index);
          const kx = x(moving && pinDrag ? pinDrag.to : k.time);
          const seconds = (k.time / FLICKS_PER_SECOND).toFixed(2);
          return (
            // biome-ignore lint/suspicious/noArrayIndexKey: le point garde son rang pendant un geste (capture du pointeur)
            <g key={index}>
              {pinned && (
                <line
                  x1={kx}
                  x2={kx}
                  y1={PAD.top}
                  y2={HEIGHT - PAD.bottom}
                  className="pointer-events-none stroke-accent"
                />
              )}
              <rect
                x={kx - 4}
                y={y(k.value) - 4}
                width={8}
                height={8}
                transform={`rotate(45 ${kx} ${y(k.value)})`}
                className={`pointer-events-none ${active || pinned ? "fill-accent" : "fill-fg"}`}
              />
              {pointLabels && !active && (
                <text
                  x={Math.min(Math.max(x(k.time), PAD.left + 14), width - PAD.right - 14)}
                  y={y(k.value) < PAD.top + 14 ? y(k.value) + 16 : y(k.value) - 8}
                  textAnchor="middle"
                  className="pointer-events-none fill-fg-muted text-[10px] tabular"
                >
                  {label(k.value)}
                </text>
              )}
              <circle
                cx={kx}
                cy={y(k.value)}
                r={11}
                tabIndex={0}
                role="slider"
                aria-valuenow={k.value}
                aria-valuetext={label(k.value)}
                aria-valuemin={0.1}
                aria-valuemax={10}
                aria-label={
                  pinned
                    ? t("speed.pinPoint", { time: seconds })
                    : t("speed.point", { time: seconds, value: label(k.value) })
                }
                className={`fill-transparent outline-none focus-visible:stroke-accent ${pinned ? "cursor-ew-resize" : "cursor-grab active:cursor-grabbing"}`}
                onPointerDown={startKey(index)}
                onKeyDown={onKey(index)}
              >
                <title>{pinned ? t("speed.pinPointHint") : t("speed.pointHint")}</title>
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
