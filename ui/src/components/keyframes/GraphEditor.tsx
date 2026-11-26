import { type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { type Clip, type Command_Deserialize, commands, type PropPath } from "../../bindings";
import { useStore } from "../../lib/store";
import { animatedProps } from "../../project/animation";
import { run } from "../../project/dispatch";
import { selectKeyframes, useKeyframeSelection } from "../../project/keyframes";
import { quantizedSeconds, usePlayheadSelector } from "../../project/playhead";
import { propKey, propLabel, sameProp } from "../../project/props";
import { useSequence } from "../../project/useProject";
import { selectionStore } from "../../state/selection";
import { FLICKS_PER_SECOND, flicksToSeconds, secondsToFlicks } from "../../time";
import {
  type Bounds,
  boundsOf,
  type Channel,
  channelsOf,
  clampKeyTime,
  easingFromHandle,
  type GraphKey,
  handlesOf,
  moveKeyCommands,
  sampleChannel,
} from "./graphModel";

/**
 * Éditeur valeur / temps (audit 04, n° 5), niveau Expert du panneau Courbe : la valeur d'une
 * propriété animée le long du clip, ses keyframes déplaçables (temps et valeur, Maj garde
 * l'instant) et, entre deux keyframes, les poignées de la courbe quand c'est une Bézier. Rien
 * n'est envoyé pendant le geste (aperçu dans le viewer) : UNE transaction au relâchement.
 * Le cadre suit les courbes en douceur (pas de saut) mais reste figé pendant un geste, pour que
 * le point reste sous le pointeur.
 */

const HEIGHT = 200;
const PAD = { left: 8, right: 8, top: 12, bottom: 18 };
const COLORS = ["var(--color-accent)", "var(--color-fg-muted)"];

type Drag =
  | { kind: "key"; channel: number; index: number; time: number; value: number }
  | { kind: "handle"; channel: number; index: number; which: 1 | 2; time: number; value: number };

/** Largeur de l'élément, suivie au redimensionnement. */
function useWidth(ref: React.RefObject<HTMLElement | null>): number {
  const [width, setWidth] = useState(320);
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

/** Cadre affiché qui rejoint la cible en ~120 ms (approche exponentielle), interruptible. */
function useSmoothBounds(target: Bounds, frozen: boolean): Bounds {
  const [shown, setShown] = useState(target);
  const current = useRef(target);
  const key = `${target.t0}|${target.t1}|${target.v0}|${target.v1}`;
  // biome-ignore lint/correctness/useExhaustiveDependencies: `key` résume la cible
  useEffect(() => {
    if (frozen) return;
    const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    if (reduced) {
      current.current = target;
      setShown(target);
      return;
    }
    let frame = 0;
    let last = performance.now();
    const tick = (now: number) => {
      const k = 1 - Math.exp(-(now - last) / 40);
      last = now;
      const c = current.current;
      const next = {
        t0: c.t0 + (target.t0 - c.t0) * k,
        t1: c.t1 + (target.t1 - c.t1) * k,
        v0: c.v0 + (target.v0 - c.v0) * k,
        v1: c.v1 + (target.v1 - c.v1) * k,
      };
      const done =
        Math.abs(next.t0 - target.t0) + Math.abs(next.t1 - target.t1) <
          (target.t1 - target.t0) * 1e-3 &&
        Math.abs(next.v0 - target.v0) + Math.abs(next.v1 - target.v1) <
          (target.v1 - target.v0) * 1e-3;
      current.current = done ? target : next;
      setShown(current.current);
      if (!done) frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [key, frozen]);
  return shown;
}

export function GraphEditor() {
  const { t } = useTranslation();
  const sequence = useSequence();
  const selected = useStore(selectionStore).clips;
  const keySelection = useKeyframeSelection();
  const clips = sequence?.tracks.flatMap((tr) => tr.clips) ?? [];
  // Le clip de la keyframe choisie, sinon le premier clip sélectionné qui est animé.
  const clip =
    clips.find((c) => c.id === keySelection[0]?.clip) ??
    clips.find((c) => selected.includes(c.id) && animatedProps(c).length > 0);
  const props = clip ? animatedProps(clip) : [];
  const [chosen, setChosen] = useState<PropPath | null>(null);
  const fromSelection = keySelection.find((r) => r.clip === clip?.id)?.prop;
  const prop =
    props.find((p) => chosen && sameProp(p, chosen)) ??
    props.find((p) => fromSelection && sameProp(p, fromSelection)) ??
    props[0];

  if (!sequence || !clip || !prop) {
    return <p className="text-sm text-fg-muted">{t("keyframes.graph.empty")}</p>;
  }
  return (
    <div className="flex flex-col gap-2">
      {props.length > 1 && (
        <div
          role="radiogroup"
          aria-label={t("keyframes.graph.props")}
          className="flex flex-wrap gap-1"
        >
          {props.map((p) => {
            const on = sameProp(p, prop);
            return (
              <button
                key={propKey(p)}
                type="button"
                aria-pressed={on}
                onClick={() => setChosen(p)}
                className={`h-6 rounded-sm px-1.5 text-2xs transition-colors duration-(--dur-fast) ease-(--ease-out) ${on ? "bg-accent-subtle text-fg" : "text-fg-muted hover:bg-surface-raised hover:text-fg"}`}
              >
                {propLabel(p, clip)}
              </button>
            );
          })}
        </div>
      )}
      <Graph clip={clip} prop={prop} fps={sequence.fps} />
    </div>
  );
}

function Graph({
  clip,
  prop,
  fps,
}: {
  clip: Clip;
  prop: PropPath;
  fps: { num: number; den: number };
}) {
  const { t } = useTranslation();
  const box = useRef<HTMLDivElement>(null);
  const width = useWidth(box);
  const [drag, setDrag] = useState<Drag | null>(null);
  // Geste validé, montré jusqu’à ce que le projet revienne avec : la courbe ne saute pas en arrière.
  const [settling, setSettling] = useState<Drag | null>(null);
  const frame = Math.round((FLICKS_PER_SECOND * fps.den) / fps.num);
  const channels = channelsOf(clip, prop);
  const channelsKey = JSON.stringify(channels);
  // biome-ignore lint/correctness/useExhaustiveDependencies: le projet à jour remplace l'attente
  useEffect(() => setSettling(null), [channelsKey]);
  const target = boundsOf(channels, clip.duration, FLICKS_PER_SECOND);
  const bounds = useSmoothBounds(target, drag !== null);
  const seconds = usePlayheadSelector((s) => quantizedSeconds(s, 30));
  const playhead = secondsToFlicks(seconds) - clip.timeline_start;

  const innerW = width - PAD.left - PAD.right;
  const innerH = HEIGHT - PAD.top - PAD.bottom;
  const tSpan = Math.max(1, bounds.t1 - bounds.t0);
  const vSpan = bounds.v1 - bounds.v0 || 1;
  const x = (time: number) => PAD.left + ((time - bounds.t0) / tSpan) * innerW;
  const y = (value: number) => PAD.top + (1 - (value - bounds.v0) / vSpan) * innerH;
  const toData = (clientX: number, clientY: number): [number, number] => {
    const rect = box.current?.getBoundingClientRect();
    if (!rect) return [0, 0];
    const px = clientX - rect.left;
    const py = clientY - rect.top;
    return [
      bounds.t0 + ((px - PAD.left) / innerW) * tSpan,
      bounds.v0 + (1 - (py - PAD.top) / innerH) * vSpan,
    ];
  };

  /** Canaux avec le geste en cours appliqué (ce que l'écran montre). */
  const shownChannels: Channel[] = channels.map((ch, c) => {
    const d = drag ?? settling;
    if (!d || d.channel !== c) return ch;
    const keys = ch.keys.map((k) => ({ ...k }));
    const k = keys[d.index];
    const next = keys[d.index + 1];
    if (d.kind === "key" && k) {
      k.time = d.time;
      k.value = d.value;
    }
    if (d.kind === "handle" && k && next)
      k.easing = easingFromHandle(k, next, d.which, d.time, d.value);
    return { ...ch, keys };
  });

  const commandsFor = (d: Drag): Command_Deserialize[] => {
    const ch = channels[d.channel];
    const key = ch?.keys[d.index];
    const next = ch?.keys[d.index + 1];
    if (!ch || !key) return [];
    if (d.kind === "key") return moveKeyCommands(clip, prop, ch.axis, key, d.time, d.value);
    if (!next) return [];
    return [
      {
        type: "SetKeyframeEasing",
        keys: [{ clip: clip.id, prop, time: key.time }],
        easing: easingFromHandle(key, next, d.which, d.time, d.value),
      },
    ];
  };

  // Aperçu dans le viewer : une fois par image au plus.
  const previewFrame = useRef(0);
  const preview = (d: Drag | null) => {
    cancelAnimationFrame(previewFrame.current);
    previewFrame.current = requestAnimationFrame(() => {
      const list = d ? commandsFor(d) : [];
      void commands.showInViewer(
        list.length > 0 ? { label: "", origin: "user", commands: list } : null,
      );
    });
  };

  const commit = (d: Drag) => {
    const list = commandsFor(d);
    cancelAnimationFrame(previewFrame.current);
    void commands.showInViewer(null);
    if (list.length === 0) return;
    setSettling(d);
    void run("history.editKeyframe", list).then((ok) => {
      if (!ok) setSettling(null);
      if (ok && d.kind === "key") selectKeyframes([{ clip: clip.id, prop, time: d.time }]);
    });
  };

  const startKey = (channel: number, index: number) => (e: PointerEvent<SVGElement>) => {
    const key = channels[channel]?.keys[index];
    if (!key || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    selectKeyframes([{ clip: clip.id, prop, time: key.time }]);
    setDrag({ kind: "key", channel, index, time: key.time, value: key.value });
  };
  const startHandle =
    (channel: number, index: number, which: 1 | 2, at: [number, number]) =>
    (e: PointerEvent<SVGElement>) => {
      if (e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      setDrag({ kind: "handle", channel, index, which, time: at[0], value: at[1] });
    };
  const onMove = (e: PointerEvent<SVGElement>) => {
    if (!drag) return;
    const [time, value] = toData(e.clientX, e.clientY);
    const keys = channels[drag.channel]?.keys ?? [];
    const next: Drag =
      drag.kind === "key"
        ? {
            ...drag,
            // Maj : la valeur seulement (l'instant ne bouge pas).
            time: e.shiftKey
              ? (keys[drag.index]?.time ?? drag.time)
              : clampKeyTime(keys, drag.index, time, frame, clip.duration),
            value,
          }
        : { ...drag, time, value };
    setDrag(next);
    preview(next);
  };
  const onUp = () => {
    if (drag) commit(drag);
    setDrag(null);
  };

  /** Clavier sur un point : ←/→ une image, ↑/↓ 1 % de la hauteur (Maj : 10 %). */
  const onKey = (channel: number, index: number) => (e: KeyboardEvent<SVGElement>) => {
    const keys = channels[channel]?.keys ?? [];
    const key = keys[index];
    if (!key) return;
    const step = (e.shiftKey ? 0.1 : 0.01) * vSpan;
    let d: Drag | null = null;
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      const dir = e.key === "ArrowLeft" ? -1 : 1;
      const time = clampKeyTime(keys, index, key.time + dir * frame, frame, clip.duration);
      d = { kind: "key", channel, index, time, value: key.value };
    } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      const value = key.value + (e.key === "ArrowUp" ? step : -step);
      d = { kind: "key", channel, index, time: key.time, value };
    }
    if (!d) return;
    e.preventDefault();
    commit(d);
  };

  const path = (keys: GraphKey[]) =>
    sampleChannel(keys)
      .map(([tm, v], i) => `${i === 0 ? "M" : "L"}${x(tm).toFixed(1)},${y(v).toFixed(1)}`)
      .join(" ");
  const fmt = (v: number) => (Math.abs(vSpan) < 5 ? v.toFixed(2) : Math.round(v).toString());
  const label = propLabel(prop, clip);

  return (
    <div ref={box} className="relative w-full">
      <svg
        width={width}
        height={HEIGHT}
        role="img"
        aria-label={t("keyframes.graph.label", { prop: label })}
        className="block rounded-md bg-bg"
        onPointerMove={onMove}
        onPointerUp={onUp}
        onPointerCancel={onUp}
      >
        <text x={PAD.left + 2} y={PAD.top + 8} className="fill-fg-subtle text-[10px]">
          {fmt(bounds.v1)}
        </text>
        <text x={PAD.left + 2} y={HEIGHT - PAD.bottom - 2} className="fill-fg-subtle text-[10px]">
          {fmt(bounds.v0)}
        </text>
        <text x={PAD.left} y={HEIGHT - 4} className="fill-fg-subtle text-[10px]">
          {flicksToSeconds(bounds.t0).toFixed(2)} s
        </text>
        <text
          x={width - PAD.right}
          y={HEIGHT - 4}
          textAnchor="end"
          className="fill-fg-subtle text-[10px]"
        >
          {flicksToSeconds(bounds.t1).toFixed(2)} s
        </text>
        {playhead >= bounds.t0 && playhead <= bounds.t1 && (
          <line
            x1={x(playhead)}
            x2={x(playhead)}
            y1={PAD.top}
            y2={HEIGHT - PAD.bottom}
            className="stroke-accent opacity-50"
          />
        )}
        {shownChannels.map((ch, c) => (
          <path
            key={ch.axis ?? "v"}
            d={path(ch.keys)}
            fill="none"
            stroke={COLORS[c] ?? COLORS[0]}
            strokeWidth={1.5}
          />
        ))}
        {/* Poignées : sur le premier canal dont la valeur change dans ce segment. */}
        {shownChannels[0]?.keys.slice(0, -1).map((_, index) => {
          const c = shownChannels.findIndex((ch) => {
            const a = ch.keys[index];
            const b = ch.keys[index + 1];
            return a && b && handlesOf(a, b);
          });
          const ch = shownChannels[c];
          const a = ch?.keys[index];
          const b = ch?.keys[index + 1];
          const h = a && b ? handlesOf(a, b) : null;
          if (!h || !a || !b) return null;
          return (
            // biome-ignore lint/suspicious/noArrayIndexKey: un segment par rang de keyframe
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
                      onPointerDown={startHandle(c, index, which, p)}
                    />
                  </g>
                );
              })}
            </g>
          );
        })}
        {shownChannels.map((ch, c) =>
          ch.keys.map((k, index) => {
            const active = drag?.kind === "key" && drag.channel === c && drag.index === index;
            return (
              // biome-ignore lint/suspicious/noArrayIndexKey: la keyframe garde son rang pendant un geste (sinon la capture du pointeur se perd)
              <g key={`${ch.axis ?? "v"}-${index}`}>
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
                  aria-valuetext={fmt(k.value)}
                  aria-valuemin={bounds.v0}
                  aria-valuemax={bounds.v1}
                  aria-label={t("keyframes.graph.key", {
                    time: flicksToSeconds(k.time).toFixed(2),
                    value: fmt(k.value),
                  })}
                  className="cursor-grab fill-transparent outline-none focus-visible:stroke-accent active:cursor-grabbing"
                  onPointerDown={startKey(c, index)}
                  onKeyDown={onKey(c, index)}
                >
                  <title>{t("keyframes.graph.hint")}</title>
                </circle>
              </g>
            );
          }),
        )}
      </svg>
    </div>
  );
}
