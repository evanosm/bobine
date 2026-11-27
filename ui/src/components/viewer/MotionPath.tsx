import { type PointerEvent, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  type Clip,
  type Command_Deserialize,
  commands,
  type Rational,
  type Tangents,
} from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { run } from "../../project/dispatch";
import { applyFrame, type ParentFrame, turnBack } from "../../project/parenting";
import { flicksToSeconds } from "../../time";
import {
  draggedTangents,
  type PathKey,
  pathD,
  pathDots,
  pathKeys,
  type Side,
} from "./pathGeometry";

/**
 * Chemin de mouvement du calque choisi (0.6-A, tangentes en 0.6) : la trajectoire de sa position
 * animée, un point par image (l'espacement montre la vitesse), un carré par keyframe déplaçable
 * et, sur une keyframe courbe, ses poignées de tangente. Alt+glisser un carré tire des tangentes
 * d'une keyframe droite ; double-clic la remet droite ; Alt sur une poignée casse la symétrie.
 * Un geste = UNE transaction (`SetKeyframe` sans easing, ou `SetKeyframeTangents`), aperçu dans
 * le viewer pendant le geste.
 */

type Point = { x: number; y: number };

type Drag =
  | { kind: "key"; time: number; start: Point; at: Point; x: number; y: number; moved: boolean }
  | {
      kind: "tangent";
      time: number;
      side: Side;
      /** Poignée tirée au début du geste (relative au point de la keyframe). */
      start: Point;
      before: Tangents | null;
      tangents: Tangents;
      x: number;
      y: number;
      moved: boolean;
    };

const sameTangents = (a: Tangents | null, b: Tangents | null) =>
  JSON.stringify(a) === JSON.stringify(b);

export function MotionPath({
  clip,
  fps,
  parent,
  fit,
  toScreen,
  origin,
}: {
  clip: Clip;
  fps: Rational;
  parent: ParentFrame;
  /** Facteur d'ajustement du calque : l'ancre (pixels du média) passe en pixels de séquence. */
  fit: number;
  toScreen: number;
  /** Centre du cadre de l'image, en pixels du viewer. */
  origin: Point;
}) {
  const { t } = useTranslation();
  const [drag, setDrag] = useState<Drag | null>(null);
  const frame = useRef(0);
  const keys: PathKey[] = pathKeys(clip).map((k) => {
    if (!drag || k.time !== drag.time) return k;
    return drag.kind === "key" ? { ...k, at: drag.at } : { ...k, tangents: drag.tangents };
  });
  if (keys.length < 2) return null;
  const anchor = clip.props.transform.anchor ?? { x: 0, y: 0 };
  // Le point suivi est l'ancre du calque (son pivot), passée par les parents.
  const screen = (p: Point): Point => {
    const world = applyFrame(parent, {
      x: p.x + fit * (anchor.x ?? 0),
      y: p.y + fit * (anchor.y ?? 0),
    });
    return { x: origin.x + world.x * toScreen, y: origin.y + world.y * toScreen };
  };
  const points = keys.map((k) => screen(k.at));
  const dots = pathDots(keys, fps).map(screen);

  const commandsFor = (d: Drag): Command_Deserialize[] =>
    d.kind === "key"
      ? [
          {
            type: "SetKeyframe",
            clip: clip.id,
            prop: "position",
            time: d.time,
            value: d.at,
            easing: null,
          },
        ]
      : [{ type: "SetKeyframeTangents", clip: clip.id, time: d.time, tangents: d.tangents }];
  const preview = (d: Drag) => {
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => {
      void commands
        .showInViewer({ label: "", origin: "user", commands: commandsFor(d) })
        .catch(reportIpcError);
    });
  };
  /** Le déplacement du pointeur depuis le début du geste, en pixels de séquence. */
  const delta = (d: Drag, e: PointerEvent<SVGElement>) =>
    turnBack(parent, { x: (e.clientX - d.x) / toScreen, y: (e.clientY - d.y) / toScreen });

  const capture = (e: PointerEvent<SVGElement>) => {
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
  };
  const downKey = (k: PathKey) => (e: PointerEvent<SVGElement>) => {
    if (e.button !== 0) return;
    capture(e);
    const at = { x: e.clientX, y: e.clientY };
    // Alt : tirer de nouvelles tangentes depuis la keyframe (sortie sous le pointeur, entrée en
    // miroir) ; `before: null` les veut symétriques même si Alt reste enfoncé.
    if (e.altKey)
      setDrag({
        kind: "tangent",
        time: k.time,
        side: "out",
        start: { x: 0, y: 0 },
        before: null,
        tangents: { in_handle: { x: 0, y: 0 }, out_handle: { x: 0, y: 0 } },
        ...at,
        moved: false,
      });
    else setDrag({ kind: "key", time: k.time, start: k.at, at: k.at, ...at, moved: false });
  };
  const downHandle = (k: PathKey, side: Side, h: Point) => (e: PointerEvent<SVGElement>) => {
    if (e.button !== 0 || !k.tangents) return;
    capture(e);
    setDrag({
      kind: "tangent",
      time: k.time,
      side,
      start: h,
      before: k.tangents,
      tangents: k.tangents,
      x: e.clientX,
      y: e.clientY,
      moved: false,
    });
  };
  const move = (e: PointerEvent<SVGElement>) => {
    if (!drag) return;
    const d = delta(drag, e);
    const moved = drag.moved || Math.hypot(e.clientX - drag.x, e.clientY - drag.y) > 3;
    const next: Drag =
      drag.kind === "key"
        ? {
            ...drag,
            at: { x: Math.round(drag.start.x + d.x), y: Math.round(drag.start.y + d.y) },
            moved,
          }
        : {
            ...drag,
            tangents: draggedTangents(
              drag.before,
              drag.side,
              { x: drag.start.x + d.x, y: drag.start.y + d.y },
              e.altKey && drag.before !== null,
            ),
            moved,
          };
    setDrag(next);
    preview(next);
  };
  const up = () => {
    if (!drag) return;
    cancelAnimationFrame(frame.current);
    const changed =
      drag.kind === "key"
        ? drag.at.x !== drag.start.x || drag.at.y !== drag.start.y
        : !sameTangents(drag.tangents, drag.before);
    if (drag.moved && changed)
      void run(drag.kind === "key" ? "history.transform" : "history.motionPath", commandsFor(drag));
    else void commands.showInViewer(null).catch(reportIpcError);
    setDrag(null);
  };
  /** Double-clic sur une keyframe courbe : le chemin redevient droit autour d'elle. */
  const straighten = (k: PathKey) => () => {
    if (!k.tangents) return;
    void run("history.motionPath", [
      { type: "SetKeyframeTangents", clip: clip.id, time: k.time, tangents: null },
    ]);
  };

  const gesture = { onPointerMove: move, onPointerUp: up, onPointerCancel: up };
  return (
    <svg
      aria-hidden={false}
      className="pointer-events-none absolute inset-0 h-full w-full overflow-visible"
    >
      <title>{t("viewer.motionPath")}</title>
      <path d={pathD(keys, screen)} fill="none" className="stroke-accent/60" strokeWidth={1} />
      {dots.map((p, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: un point par image, dans l'ordre
        <circle key={i} cx={p.x} cy={p.y} r={1.5} className="fill-accent/70" />
      ))}
      {keys.map((k, i) => {
        const p = points[i];
        if (!p || !k.tangents) return null;
        // La première keyframe n'a pas d'entrée, la dernière pas de sortie.
        const sides: Side[] = i === 0 ? ["out"] : i === keys.length - 1 ? ["in"] : ["in", "out"];
        return (
          <g key={`t${k.time}`}>
            {sides.map((side) => {
              const raw = side === "in" ? k.tangents?.in_handle : k.tangents?.out_handle;
              const h = { x: raw?.x ?? 0, y: raw?.y ?? 0 };
              if (h.x === 0 && h.y === 0) return null;
              const tip = screen({ x: k.at.x + h.x, y: k.at.y + h.y });
              return (
                <g key={side}>
                  <line x1={p.x} y1={p.y} x2={tip.x} y2={tip.y} className="stroke-accent/60" />
                  <circle
                    cx={tip.x}
                    cy={tip.y}
                    r={3.5}
                    className="pointer-events-none fill-viewer-handle stroke-accent"
                  />
                  <circle
                    cx={tip.x}
                    cy={tip.y}
                    r={9}
                    aria-label={t("viewer.pathTangent")}
                    className="pointer-events-auto cursor-grab fill-transparent active:cursor-grabbing"
                    onPointerDown={downHandle(k, side, h)}
                    {...gesture}
                  >
                    <title>{t("viewer.pathTangent")}</title>
                  </circle>
                </g>
              );
            })}
          </g>
        );
      })}
      {keys.map((k, i) => {
        const p = points[i];
        if (!p) return null;
        const label = t("viewer.pathKey", { time: flicksToSeconds(k.time).toFixed(2) });
        return (
          // biome-ignore lint/a11y/noStaticElementInteractions: geste à la souris ; au clavier, la valeur se règle dans l'Inspector
          <rect
            key={k.time}
            x={p.x - 4}
            y={p.y - 4}
            width={8}
            height={8}
            aria-label={label}
            className="pointer-events-auto cursor-move fill-viewer-handle stroke-accent"
            onPointerDown={downKey(k)}
            onDoubleClick={straighten(k)}
            {...gesture}
          >
            <title>{`${label}\n${t("viewer.pathKeyHint")}`}</title>
          </rect>
        );
      })}
    </svg>
  );
}
