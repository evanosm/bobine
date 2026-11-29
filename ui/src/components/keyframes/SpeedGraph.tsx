import { type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { type Clip, type Command_Deserialize, commands, type PropPath } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { run } from "../../project/dispatch";
import { selectKeyframes, toggleKeyframe, useKeyframeSelection } from "../../project/keyframes";
import { quantizedSeconds, usePlayheadSelector } from "../../project/playhead";
import { propLabel, sameProp } from "../../project/props";
import { flicksToSeconds, secondsToFlicks } from "../../time";
import { Button } from "../ui/Button";
import { Tooltip } from "../ui/Tooltip";
import type { GraphSpan } from "./GraphEditor";
import { useSmoothBounds, useWidth } from "./graphFrame";
import {
  aroundKey,
  easingFromSpeedHandle,
  edgeSpeed,
  isContinuous,
  type SpeedSegment,
  sampleSpeed,
  smoothCommands,
  speedBounds,
  speedHandles,
  speedSegments,
  withEdgeSpeed,
} from "./graphModel";

/**
 * Graphe de vitesse (0.6-A) : la vitesse d'une propriété animée sur toutes ses keyframes, et
 * à chaque keyframe une poignée d'influence par côté (façon After Effects) : sa longueur règle
 * la part du segment où la courbe accélère ou freine, sa hauteur la vitesse au départ ou à
 * l'arrivée. Même calcul que le moteur (`easeSlope`, `influenceOf`). Un geste = une
 * transaction (`SetKeyframeEasing`), aperçu dans le viewer.
 *
 * Vitesse continue (0.6, « continuous bezier » d'After Effects) : « Lisser » (ou double-clic sur
 * la marque d'une keyframe) donne la même vitesse des deux côtés ; tant qu'elle est continue,
 * tirer une poignée entraîne celle d'en face à la même hauteur (Alt les délie).
 */

const HEIGHT = 200;
const PAD = { left: 8, right: 8, top: 12, bottom: 18 };

type Side = "out" | "in";
type Drag = {
  index: number;
  which: Side;
  time: number;
  speed: number;
  /** Poignée d'en face entraînée (keyframe lissée), `null` si libre. */
  linked: { index: number; which: Side } | null;
};

export function SpeedGraph({
  clip,
  prop,
  height = HEIGHT,
  span,
}: {
  clip: Clip;
  prop: PropPath;
  height?: number;
  /** Plage de temps imposée (la courbe sur la timeline couvre tout le clip). */
  span?: GraphSpan;
}) {
  const { t } = useTranslation();
  const box = useRef<HTMLDivElement>(null);
  const width = useWidth(box);
  const [drag, setDrag] = useState<Drag | null>(null);
  // Geste validé, montré jusqu'à ce que le projet revienne avec : la courbe ne saute pas.
  const [settling, setSettling] = useState<Drag | null>(null);
  const segments = speedSegments(clip, prop);
  const segmentsKey = JSON.stringify(segments);
  // biome-ignore lint/correctness/useExhaustiveDependencies: le projet à jour remplace l'attente
  useEffect(() => setSettling(null), [segmentsKey]);
  const fitted = speedBounds(segments, clip.duration);
  const bounds = useSmoothBounds(span ? { ...fitted, ...span } : fitted, drag !== null);
  /** Poignée dont on tape la vitesse et l'influence (double-clic, comme Ctrl+Maj+K d'After Effects). */
  const [numeric, setNumeric] = useState<{ index: number; which: Side } | null>(null);
  const seconds = usePlayheadSelector((s) => quantizedSeconds(s, 30));
  const playhead = secondsToFlicks(seconds) - clip.timeline_start;

  const innerW = width - PAD.left - PAD.right;
  const innerH = height - PAD.top - PAD.bottom;
  const tSpan = Math.max(1, bounds.t1 - bounds.t0);
  const vSpan = bounds.v1 - bounds.v0 || 1;
  const x = (time: number) => PAD.left + ((time - bounds.t0) / tSpan) * innerW;
  const y = (speed: number) => PAD.top + (1 - (speed - bounds.v0) / vSpan) * innerH;
  const toData = (clientX: number, clientY: number): [number, number] => {
    const rect = box.current?.getBoundingClientRect();
    if (!rect) return [0, 0];
    return [
      bounds.t0 + ((clientX - rect.left - PAD.left) / innerW) * tSpan,
      bounds.v0 + (1 - (clientY - rect.top - PAD.top) / innerH) * vSpan,
    ];
  };

  const easingOf = (d: Drag) => {
    const seg = segments[d.index];
    return seg ? easingFromSpeedHandle(seg, d.which, d.time, d.speed) : null;
  };
  /** Les easings changés par un geste : la poignée tirée et, si elle est liée, celle d'en face. */
  const changesOf = (d: Drag): Map<number, ReturnType<typeof withEdgeSpeed>> => {
    const changes = new Map<number, ReturnType<typeof withEdgeSpeed>>();
    const seg = segments[d.index];
    const easing = easingOf(d);
    if (!seg || !easing) return changes;
    changes.set(d.index, easing);
    const other = d.linked ? segments[d.linked.index] : undefined;
    if (d.linked && other) {
      const speed = edgeSpeed({ ...seg, easing }, d.which);
      changes.set(d.linked.index, withEdgeSpeed(other, d.linked.which, speed));
    }
    return changes;
  };
  /** Segments avec le geste en cours appliqué (ce que l'écran montre). */
  const live = drag ?? settling;
  const liveChanges = live ? changesOf(live) : new Map();
  const shown: SpeedSegment[] = segments.map((seg, i) => {
    const easing = liveChanges.get(i);
    return easing ? { ...seg, easing } : seg;
  });

  const commandsFor = (d: Drag): Command_Deserialize[] =>
    [...changesOf(d)].flatMap(([i, easing]) => {
      const seg = segments[i];
      return seg
        ? [
            {
              type: "SetKeyframeEasing" as const,
              keys: [{ clip: clip.id, prop, time: seg.a }],
              easing,
            },
          ]
        : [];
    });

  // Aperçu dans le viewer : une fois par image au plus.
  const previewFrame = useRef(0);
  const preview = (d: Drag) => {
    cancelAnimationFrame(previewFrame.current);
    previewFrame.current = requestAnimationFrame(() => {
      void commands
        .showInViewer({ label: "", origin: "user", commands: commandsFor(d) })
        .catch(reportIpcError);
    });
  };
  const commit = (d: Drag) => {
    cancelAnimationFrame(previewFrame.current);
    void commands.showInViewer(null).catch(reportIpcError);
    const list = commandsFor(d);
    if (list.length === 0) return;
    setSettling(d);
    void run("history.editKeyframe", list).then((ok) => {
      if (!ok) setSettling(null);
    });
  };

  /** La poignée d'en face si la keyframe est lissée (vitesse continue), sinon `null`. */
  const linkedTo = (index: number, which: Side): Drag["linked"] => {
    const seg = segments[index];
    if (!seg) return null;
    const around = aroundKey(segments, which === "out" ? seg.a : seg.b);
    const before = around ? segments[around.before] : undefined;
    const after = around ? segments[around.after] : undefined;
    if (!around || !before || !after || !isContinuous(before, after)) return null;
    return which === "out"
      ? { index: around.before, which: "in" }
      : { index: around.after, which: "out" };
  };

  const start =
    (index: number, which: Side, at: [number, number]) => (e: PointerEvent<SVGElement>) => {
      if (e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      // Alt : délie une keyframe lissée (seule cette poignée bouge).
      const linked = e.altKey ? null : linkedTo(index, which);
      setDrag({ index, which, time: at[0], speed: at[1], linked });
    };
  const onMove = (e: PointerEvent<SVGElement>) => {
    if (!drag) return;
    const [time, speed] = toData(e.clientX, e.clientY);
    // Maj : la longueur seulement (la vitesse ne bouge pas).
    const next = { ...drag, time, speed: e.shiftKey ? drag.speed : speed };
    setDrag(next);
    preview(next);
  };
  const onUp = () => {
    if (drag) commit(drag);
    setDrag(null);
  };

  /** Clavier sur une poignée : ←/→ 5 % d'influence, ↑/↓ 5 % de la hauteur du graphe. */
  const onKey =
    (index: number, which: Side, at: [number, number]) => (e: KeyboardEvent<SVGElement>) => {
      const seg = segments[index];
      if (!seg) return;
      const step = (seg.b - seg.a) * 0.05;
      const linked = linkedTo(index, which);
      let d: Drag | null = null;
      if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
        const dir = e.key === "ArrowRight" ? 1 : -1;
        d = { index, which, time: at[0] + dir * step, speed: at[1], linked };
      } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
        const dir = e.key === "ArrowUp" ? 1 : -1;
        d = { index, which, time: at[0], speed: at[1] + dir * vSpan * 0.05, linked };
      }
      if (!d) return;
      e.preventDefault();
      commit(d);
    };

  // Keyframes choisies (la même sélection que la timeline et le graphe de valeur).
  const keySelection = useKeyframeSelection();
  const selectedTimes = keySelection
    .filter((r) => r.clip === clip.id && sameProp(r.prop, prop))
    .map((r) => r.time);
  const smooth = (times: number[]) => {
    const list = smoothCommands(clip, prop, segments, times);
    if (list.length > 0) void run("history.smoothSpeed", list);
  };
  const canSmooth = smoothCommands(clip, prop, segments, selectedTimes).length > 0;
  const pickKey = (time: number) => (e: PointerEvent<SVGElement>) => {
    if (e.button !== 0) return;
    const ref = { clip: clip.id, prop, time };
    if (e.shiftKey) toggleKeyframe(ref);
    else selectKeyframes([ref]);
  };

  const path = (seg: SpeedSegment) =>
    sampleSpeed(seg)
      .map(([tm, v], i) => `${i === 0 ? "M" : "L"}${x(tm).toFixed(1)},${y(v).toFixed(1)}`)
      .join(" ");
  const fmt = (v: number) => (Math.abs(vSpan) < 5 ? v.toFixed(2) : Math.round(v).toString());
  const label = propLabel(prop, clip);
  const keyTimes = [...new Set(segments.flatMap((s) => [s.a, s.b]))];

  return (
    <div ref={box} className="relative w-full">
      <svg
        width={width}
        height={height}
        role="img"
        aria-label={t("keyframes.graph.speedLabel", { prop: label })}
        className="block rounded-md bg-bg"
        onPointerMove={onMove}
        onPointerUp={onUp}
        onPointerCancel={onUp}
      >
        <text x={PAD.left + 2} y={PAD.top + 8} className="fill-fg-subtle text-[10px]">
          {t("keyframes.graph.perSecond", { value: fmt(bounds.v1) })}
        </text>
        <text x={PAD.left + 2} y={height - PAD.bottom - 2} className="fill-fg-subtle text-[10px]">
          {t("keyframes.graph.perSecond", { value: fmt(bounds.v0) })}
        </text>
        <text x={PAD.left} y={height - 4} className="fill-fg-subtle text-[10px]">
          {flicksToSeconds(bounds.t0).toFixed(2)} s
        </text>
        <text
          x={width - PAD.right}
          y={height - 4}
          textAnchor="end"
          className="fill-fg-subtle text-[10px]"
        >
          {flicksToSeconds(bounds.t1).toFixed(2)} s
        </text>
        {/* Vitesse nulle : la propriété est à l'arrêt. */}
        <line
          x1={PAD.left}
          x2={width - PAD.right}
          y1={y(0)}
          y2={y(0)}
          className="stroke-border"
          strokeDasharray="2 3"
        />
        {keyTimes.map((time) => (
          <line
            key={time}
            x1={x(time)}
            x2={x(time)}
            y1={PAD.top}
            y2={height - PAD.bottom}
            className="stroke-border"
          />
        ))}
        {playhead >= bounds.t0 && playhead <= bounds.t1 && (
          <line
            x1={x(playhead)}
            x2={x(playhead)}
            y1={PAD.top}
            y2={height - PAD.bottom}
            className="stroke-accent opacity-50"
          />
        )}
        {shown.map((seg) => (
          <path
            key={seg.a}
            d={path(seg)}
            fill="none"
            stroke="var(--color-accent)"
            strokeWidth={1.5}
          />
        ))}
        {shown.map((seg, index) => {
          const h = speedHandles(seg);
          if (!h) return null;
          return (
            <g key={`h${seg.a}`}>
              {(["out", "in"] as const).map((which) => {
                const end = which === "out" ? h.out : h.in;
                const from = which === "out" ? seg.a : seg.b;
                return (
                  <g key={which}>
                    <line
                      x1={x(from)}
                      y1={y(end[1])}
                      x2={x(end[0])}
                      y2={y(end[1])}
                      className="stroke-fg-subtle"
                    />
                    <rect
                      x={x(from) - 3}
                      y={y(end[1]) - 3}
                      width={6}
                      height={6}
                      transform={`rotate(45 ${x(from)} ${y(end[1])})`}
                      className="pointer-events-none fill-fg"
                    />
                    <circle
                      cx={x(end[0])}
                      cy={y(end[1])}
                      r={3.5}
                      className="pointer-events-none fill-surface-raised stroke-accent"
                    />
                    <circle
                      cx={x(end[0])}
                      cy={y(end[1])}
                      r={10}
                      tabIndex={0}
                      role="slider"
                      aria-valuenow={end[1]}
                      aria-valuetext={t("keyframes.graph.perSecond", { value: fmt(end[1]) })}
                      aria-label={t(
                        which === "out" ? "keyframes.graph.outHandle" : "keyframes.graph.inHandle",
                      )}
                      className="cursor-grab fill-transparent outline-none focus-visible:stroke-accent active:cursor-grabbing"
                      onPointerDown={start(index, which, end)}
                      onKeyDown={onKey(index, which, end)}
                      onDoubleClick={() => setNumeric({ index, which })}
                    >
                      <title>{t("keyframes.graph.influenceHint")}</title>
                    </circle>
                  </g>
                );
              })}
            </g>
          );
        })}
        {/* Marques des keyframes, au pied du graphe : clic choisit (Maj : en plus), double-clic lisse. */}
        {keyTimes.map((time) => {
          const cx = x(time);
          const cy = height - PAD.bottom;
          const chosen = selectedTimes.includes(time);
          return (
            <g key={`k${time}`}>
              <rect
                x={cx - 4}
                y={cy - 4}
                width={8}
                height={8}
                transform={`rotate(45 ${cx} ${cy})`}
                className={`pointer-events-none ${chosen ? "fill-accent" : "fill-fg-muted"}`}
              />
              {/* biome-ignore lint/a11y/useSemanticElements: pas de <button> dans un SVG ; Entrée choisit la keyframe */}
              <circle
                cx={cx}
                cy={cy}
                r={10}
                aria-label={t("keyframes.graph.keyMark", {
                  time: flicksToSeconds(time).toFixed(2),
                })}
                role="button"
                tabIndex={0}
                className="fill-transparent outline-none focus-visible:stroke-accent"
                onKeyDown={(e) => {
                  if (e.key !== "Enter" && e.key !== " ") return;
                  e.preventDefault();
                  selectKeyframes([{ clip: clip.id, prop, time }]);
                }}
                onPointerDown={pickKey(time)}
                onDoubleClick={() => smooth([time])}
              >
                <title>{t("keyframes.graph.smoothHint")}</title>
              </circle>
            </g>
          );
        })}
      </svg>
      {numeric &&
        (() => {
          const seg = segments[numeric.index];
          const h = seg ? speedHandles(seg) : null;
          if (!seg || !h) return null;
          const end = numeric.which === "out" ? h.out : h.in;
          const length = seg.b - seg.a;
          const reach = numeric.which === "out" ? end[0] - seg.a : seg.b - end[0];
          return (
            <HandleNumbers
              left={Math.min(Math.max(0, x(end[0]) - 80), Math.max(0, width - 160))}
              top={Math.min(y(end[1]) + 12, height - 8)}
              speed={end[1]}
              influence={(reach / Math.max(1, length)) * 100}
              unit={label}
              onClose={() => setNumeric(null)}
              onApply={(speed, influence) => {
                const share = Math.min(100, Math.max(0.1, influence)) / 100;
                const time =
                  numeric.which === "out" ? seg.a + share * length : seg.b - share * length;
                commit({
                  index: numeric.index,
                  which: numeric.which,
                  time,
                  speed,
                  linked: linkedTo(numeric.index, numeric.which),
                });
                setNumeric(null);
              }}
            />
          );
        })()}
      <div className="flex justify-end pt-1">
        <Tooltip label={t("keyframes.graph.smoothHint")}>
          <Button variant="ghost" disabled={!canSmooth} onClick={() => smooth(selectedTimes)}>
            {t("keyframes.graph.smooth")}
          </Button>
        </Tooltip>
      </div>
    </div>
  );
}

/**
 * Vitesse et influence d'une poignée en chiffres (0.6.4, UX-4) : la vitesse dans l'unité de la
 * propriété par seconde, l'influence en % du segment. Entrée applique (une transaction), Échap
 * ou un clic ailleurs referme sans rien changer.
 */
function HandleNumbers({
  left,
  top,
  speed,
  influence,
  unit,
  onApply,
  onClose,
}: {
  left: number;
  top: number;
  speed: number;
  influence: number;
  unit: string;
  onApply: (speed: number, influence: number) => void;
  onClose: () => void;
}) {
  const { t, i18n } = useTranslation();
  const round = (v: number, digits: number) => Number(v.toFixed(digits));
  const [speedText, setSpeedText] = useState(String(round(speed, 2)));
  const [influenceText, setInfluenceText] = useState(String(round(influence, 1)));
  const parse = (text: string) => Number(text.replace(",", ".").trim());
  const submit = () => {
    const s = parse(speedText);
    const i = parse(influenceText);
    if (Number.isFinite(s) && Number.isFinite(i)) onApply(s, i);
    else onClose();
  };
  const field = "h-7 w-full field px-2 text-sm text-fg tabular outline-none";
  return (
    <form
      aria-label={t("keyframes.graph.numbers", { prop: unit })}
      lang={i18n.language}
      className="float-in absolute z-10 flex w-40 flex-col gap-1.5 rounded-md bg-surface-raised p-2 shadow-[var(--shadow-float)]"
      style={{ left, top }}
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          onClose();
        }
      }}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) onClose();
      }}
    >
      <label className="flex flex-col gap-0.5 text-2xs text-fg-muted">
        {t("keyframes.graph.speedField")}
        <input
          // biome-ignore lint/a11y/noAutofocus: le champ s'ouvre sur le double-clic de l'utilisateur
          autoFocus
          inputMode="decimal"
          className={field}
          value={speedText}
          onChange={(e) => setSpeedText(e.target.value)}
        />
      </label>
      <label className="flex flex-col gap-0.5 text-2xs text-fg-muted">
        {t("keyframes.graph.influenceField")}
        <input
          inputMode="decimal"
          className={field}
          value={influenceText}
          onChange={(e) => setInfluenceText(e.target.value)}
        />
      </label>
      <button type="submit" className="sr-only">
        {t("keyframes.graph.apply")}
      </button>
    </form>
  );
}
