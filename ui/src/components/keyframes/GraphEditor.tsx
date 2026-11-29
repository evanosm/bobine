import { type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  type Clip,
  type Command_Deserialize,
  commands,
  type KeyframeRef,
  type PropPath,
} from "../../bindings";
import { useStore } from "../../lib/store";
import { animatedProps } from "../../project/animation";
import { run } from "../../project/dispatch";
import {
  sameRef,
  selectKeyframes,
  toggleKeyframe,
  useKeyframeSelection,
} from "../../project/keyframes";
import { quantizedSeconds, usePlayheadSelector } from "../../project/playhead";
import { propKey, propLabel, sameProp } from "../../project/props";
import { useSequence } from "../../project/useProject";
import { selectionStore } from "../../state/selection";
import { FLICKS_PER_SECOND, flicksToSeconds, secondsToFlicks } from "../../time";
import { useSmoothBounds, useWidth } from "./graphFrame";
import {
  boundsOf,
  type Channel,
  channelsOf,
  clampBlockDelta,
  clampKeyTime,
  easingFromHandle,
  type GraphKey,
  handlesOf,
  keysInRect,
  moveKeyCommands,
  sampleChannel,
  selectedIndices,
} from "./graphModel";
import { SpeedGraph } from "./SpeedGraph";

/**
 * Éditeur de courbes des keyframes (audit 04, n° 5 ; vitesse en 0.6-A), dans l'Inspector : la
 * VALEUR d'une propriété animée le long du clip, ses keyframes déplaçables (temps et valeur, Maj
 * garde l'instant) et, entre deux keyframes, les poignées de la courbe quand c'est une Bézier ;
 * ou sa VITESSE, avec les poignées d'influence de chaque keyframe (`SpeedGraph`). Sélection
 * multiple (0.6) : Maj+clic, rectangle sur le fond ; un geste sur une keyframe choisie déplace
 * toute la sélection. Rien n'est envoyé pendant le geste (aperçu dans le viewer) : UNE
 * transaction au relâchement. Le cadre suit les courbes en douceur (pas de saut) mais reste figé
 * pendant un geste, pour que le point reste sous le pointeur.
 */

const HEIGHT = 200;
const PAD = { left: 8, right: 8, top: 12, bottom: 18 };
const COLORS = ["var(--color-accent)", "var(--color-fg-muted)"];

type Drag =
  | {
      kind: "key";
      channel: number;
      /** La keyframe tenue, et toutes celles qui bougent avec elle. */
      index: number;
      indices: number[];
      /** Point du graphe sous le pointeur au début du geste. */
      from: [number, number];
      dt: number;
      dv: number;
    }
  | { kind: "handle"; channel: number; index: number; which: 1 | 2; time: number; value: number }
  | {
      kind: "marquee";
      from: [number, number];
      to: [number, number];
      /** Sélection gardée (Maj) à laquelle le rectangle ajoute. */
      base: KeyframeRef[];
    };

type Mode = "value" | "speed";
const MODES: Mode[] = ["value", "speed"];

/** Bouton d'un choix exclusif (propriété, valeur ou vitesse). */
function Choice({
  on,
  onClick,
  children,
}: {
  on: boolean;
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      aria-pressed={on}
      onClick={onClick}
      className={`h-6 rounded-sm px-1.5 text-2xs transition-colors duration-(--dur-fast) ease-(--ease-out) ${on ? "bg-accent-subtle text-fg" : "text-fg-muted hover:bg-surface-raised hover:text-fg"}`}
    >
      {children}
    </button>
  );
}

/** `only` : la propriété à montrer (ligne de l'Inspector), sinon celle des keyframes choisies. */
export function GraphEditor({ only }: { only?: PropPath } = {}) {
  const { t } = useTranslation();
  const sequence = useSequence();
  const selected = useStore(selectionStore).clips;
  const keySelection = useKeyframeSelection();
  const [mode, setMode] = useState<Mode>("value");
  const clips = sequence?.tracks.flatMap((tr) => tr.clips) ?? [];
  // Le clip de la keyframe choisie, sinon le premier clip sélectionné qui est animé.
  const clip =
    clips.find((c) => c.id === keySelection[0]?.clip) ??
    clips.find((c) => selected.includes(c.id) && animatedProps(c).length > 0);
  const animated = clip ? animatedProps(clip) : [];
  const props = only ? animated.filter((p) => sameProp(p, only)) : animated;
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
      <div className="flex flex-wrap items-center justify-between gap-1">
        <div role="radiogroup" aria-label={t("keyframes.graph.props")} className="flex gap-1">
          {props.length > 1 &&
            props.map((p) => (
              <Choice key={propKey(p)} on={sameProp(p, prop)} onClick={() => setChosen(p)}>
                {propLabel(p, clip)}
              </Choice>
            ))}
        </div>
        <div role="radiogroup" aria-label={t("keyframes.graph.mode")} className="flex gap-1">
          {MODES.map((m) => (
            <Choice key={m} on={mode === m} onClick={() => setMode(m)}>
              {t(`keyframes.graph.modes.${m}`)}
            </Choice>
          ))}
        </div>
      </div>
      {mode === "value" ? (
        <ValueGraph clip={clip} prop={prop} fps={sequence.fps} />
      ) : (
        <SpeedGraph clip={clip} prop={prop} />
      )}
    </div>
  );
}

/** Plage de temps imposée (relative au clip) : la courbe sur la timeline couvre tout le clip. */
export type GraphSpan = { t0: number; t1: number };

export function ValueGraph({
  clip,
  prop,
  fps,
  height = HEIGHT,
  span,
}: {
  clip: Clip;
  prop: PropPath;
  fps: { num: number; den: number };
  height?: number;
  span?: GraphSpan;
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
  const fitted = boundsOf(channels, clip.duration, FLICKS_PER_SECOND);
  const target = span ? { ...fitted, ...span } : fitted;
  const bounds = useSmoothBounds(target, drag !== null);
  const seconds = usePlayheadSelector((s) => quantizedSeconds(s, 30));
  const playhead = secondsToFlicks(seconds) - clip.timeline_start;
  // Sélection multiple (0.6) : la même que la timeline, filtrée sur cette propriété.
  const keySelection = useKeyframeSelection();
  const selectedTimes = keySelection
    .filter((r) => r.clip === clip.id && sameProp(r.prop, prop))
    .map((r) => r.time);
  const refAt = (time: number): KeyframeRef => ({ clip: clip.id, prop, time });

  const innerW = width - PAD.left - PAD.right;
  const innerH = height - PAD.top - PAD.bottom;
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
    if (!d || d.kind === "marquee") return ch;
    const keys = ch.keys.map((k) => ({ ...k }));
    if (d.kind === "key") {
      // L'instant bouge sur tous les axes, la valeur sur l'axe tiré.
      for (const i of d.indices) {
        const k = keys[i];
        if (!k) continue;
        k.time += d.dt;
        if (c === d.channel) k.value += d.dv;
      }
      return { ...ch, keys };
    }
    if (d.channel !== c) return ch;
    const k = keys[d.index];
    const next = keys[d.index + 1];
    if (k && next) k.easing = easingFromHandle(k, next, d.which, d.time, d.value);
    return { ...ch, keys };
  });

  const commandsFor = (d: Drag): Command_Deserialize[] => {
    if (d.kind === "marquee") return [];
    const ch = channels[d.channel];
    if (!ch) return [];
    if (d.kind === "key")
      return moveKeyCommands(clip, prop, ch.axis, ch.keys, d.indices, d.dt, d.dv);
    const key = ch.keys[d.index];
    const next = ch.keys[d.index + 1];
    if (!key || !next) return [];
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
    if (list.length === 0 || d.kind === "marquee") return;
    setSettling(d);
    const moved =
      d.kind === "key"
        ? d.indices.flatMap((i) => {
            const k = channels[d.channel]?.keys[i];
            return k ? [refAt(k.time + d.dt)] : [];
          })
        : [];
    void run("history.editKeyframe", list).then((ok) => {
      if (!ok) setSettling(null);
      if (ok && moved.length > 0) selectKeyframes(moved);
    });
  };

  /** Les keyframes que déplace un geste sur `index` : la sélection s'il en fait partie. */
  const groupOf = (keys: GraphKey[], index: number): number[] => {
    const key = keys[index];
    if (!key || !selectedTimes.includes(key.time)) return [index];
    return selectedIndices(keys, selectedTimes);
  };

  const startKey = (channel: number, index: number) => (e: PointerEvent<SVGElement>) => {
    const keys = channels[channel]?.keys ?? [];
    const key = keys[index];
    if (!key || e.button !== 0) return;
    e.stopPropagation();
    // Maj+clic : ajoute ou retire la keyframe de la sélection, sans la déplacer.
    if (e.shiftKey) {
      toggleKeyframe(refAt(key.time));
      return;
    }
    e.currentTarget.setPointerCapture(e.pointerId);
    if (!selectedTimes.includes(key.time)) selectKeyframes([refAt(key.time)]);
    const [time, value] = toData(e.clientX, e.clientY);
    setDrag({
      kind: "key",
      channel,
      index,
      indices: groupOf(keys, index),
      from: [time, value],
      dt: 0,
      dv: 0,
    });
  };
  const startHandle =
    (channel: number, index: number, which: 1 | 2, at: [number, number]) =>
    (e: PointerEvent<SVGElement>) => {
      if (e.button !== 0) return;
      e.stopPropagation();
      e.currentTarget.setPointerCapture(e.pointerId);
      setDrag({ kind: "handle", channel, index, which, time: at[0], value: at[1] });
    };
  /** Sur le fond : un rectangle choisit les keyframes qu'il couvre (Maj : en plus). */
  const startMarquee = (e: PointerEvent<SVGElement>) => {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const [time, value] = toData(e.clientX, e.clientY);
    setDrag({
      kind: "marquee",
      from: [time, value],
      to: [time, value],
      base: e.shiftKey ? keySelection : [],
    });
  };
  const marqueeRefs = (d: Extract<Drag, { kind: "marquee" }>): KeyframeRef[] => {
    const hit = keysInRect(channels, d.from[0], d.to[0], d.from[1], d.to[1]);
    const refs = hit.flatMap((i) => {
      const k = channels[0]?.keys[i];
      return k ? [refAt(k.time)] : [];
    });
    return [...d.base, ...refs.filter((r) => !d.base.some((b) => sameRef(b, r)))];
  };
  const onMove = (e: PointerEvent<SVGElement>) => {
    if (!drag) return;
    const [time, value] = toData(e.clientX, e.clientY);
    if (drag.kind === "marquee") {
      setDrag({ ...drag, to: [time, value] });
      return;
    }
    if (drag.kind === "handle") {
      const next = { ...drag, time, value };
      setDrag(next);
      preview(next);
      return;
    }
    const keys = channels[drag.channel]?.keys ?? [];
    const key = keys[drag.index];
    const raw = time - drag.from[0];
    // Maj : la valeur seulement (l'instant ne bouge pas).
    let dt = 0;
    if (!e.shiftKey && key)
      dt =
        drag.indices.length === 1
          ? clampKeyTime(keys, drag.index, key.time + raw, frame, clip.duration) - key.time
          : clampBlockDelta(keys, drag.indices, raw, frame, clip.duration);
    const next = { ...drag, dt, dv: value - drag.from[1] };
    setDrag(next);
    preview(next);
  };
  const onUp = () => {
    if (drag?.kind === "marquee") {
      const d = drag;
      // Un clic sans glisser sur le fond vide la sélection (Maj : la garde).
      selectKeyframes(marqueeRefs(d));
    } else if (drag) commit(drag);
    setDrag(null);
  };

  /** Clavier sur un point : ←/→ une image, ↑/↓ 1 % de la hauteur (Maj : 10 %), avec sa sélection. */
  const onKey = (channel: number, index: number) => (e: KeyboardEvent<SVGElement>) => {
    const keys = channels[channel]?.keys ?? [];
    const key = keys[index];
    if (!key) return;
    const indices = groupOf(keys, index);
    const step = (e.shiftKey ? 0.1 : 0.01) * vSpan;
    let dt = 0;
    let dv = 0;
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      const dir = e.key === "ArrowLeft" ? -1 : 1;
      dt =
        indices.length === 1
          ? clampKeyTime(keys, index, key.time + dir * frame, frame, clip.duration) - key.time
          : clampBlockDelta(keys, indices, dir * frame, frame, clip.duration);
    } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      dv = e.key === "ArrowUp" ? step : -step;
    } else return;
    e.preventDefault();
    commit({ kind: "key", channel, index, indices, from: [0, 0], dt, dv });
  };

  const path = (ch: Channel) =>
    sampleChannel(ch.keys, 32, ch.axis)
      .map(([tm, v], i) => `${i === 0 ? "M" : "L"}${x(tm).toFixed(1)},${y(v).toFixed(1)}`)
      .join(" ");
  const fmt = (v: number) => (Math.abs(vSpan) < 5 ? v.toFixed(2) : Math.round(v).toString());
  const label = propLabel(prop, clip);
  const marquee = drag?.kind === "marquee" ? drag : null;
  const shownSelection = marquee !== null ? marqueeRefs(marquee).map((r) => r.time) : selectedTimes;

  return (
    <div ref={box} className="relative w-full">
      <svg
        width={width}
        height={height}
        role="img"
        aria-label={t("keyframes.graph.label", { prop: label })}
        className="block rounded-md bg-bg"
        onPointerDown={startMarquee}
        onPointerMove={onMove}
        onPointerUp={onUp}
        onPointerCancel={onUp}
      >
        <text x={PAD.left + 2} y={PAD.top + 8} className="fill-fg-subtle text-[10px]">
          {fmt(bounds.v1)}
        </text>
        <text x={PAD.left + 2} y={height - PAD.bottom - 2} className="fill-fg-subtle text-[10px]">
          {fmt(bounds.v0)}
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
        {playhead >= bounds.t0 && playhead <= bounds.t1 && (
          <line
            x1={x(playhead)}
            x2={x(playhead)}
            y1={PAD.top}
            y2={height - PAD.bottom}
            className="stroke-accent opacity-50"
          />
        )}
        {shownChannels.map((ch, c) => (
          <path
            key={ch.axis ?? "v"}
            d={path(ch)}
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
        {marquee && (
          <rect
            x={Math.min(x(marquee.from[0]), x(marquee.to[0]))}
            y={Math.min(y(marquee.from[1]), y(marquee.to[1]))}
            width={Math.abs(x(marquee.to[0]) - x(marquee.from[0]))}
            height={Math.abs(y(marquee.to[1]) - y(marquee.from[1]))}
            className="pointer-events-none fill-accent-subtle stroke-accent"
            strokeWidth={1}
          />
        )}
        {shownChannels.map((ch, c) =>
          ch.keys.map((k, index) => {
            const original = channels[c]?.keys[index];
            const chosen = original ? shownSelection.includes(original.time) : false;
            return (
              // biome-ignore lint/suspicious/noArrayIndexKey: la keyframe garde son rang pendant un geste (sinon la capture du pointeur se perd)
              <g key={`${ch.axis ?? "v"}-${index}`}>
                <rect
                  x={x(k.time) - 4}
                  y={y(k.value) - 4}
                  width={8}
                  height={8}
                  transform={`rotate(45 ${x(k.time)} ${y(k.value)})`}
                  className={`pointer-events-none ${chosen ? "fill-accent" : "fill-fg"}`}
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
