import { type PointerEvent as ReactPointerEvent, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type Rational, type Sequence } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import type { ActiveCamera } from "../../project/camera";
import { run } from "../../project/dispatch";
import { numberAt, type Point, vecAt } from "../../project/motion";
import { type ParentFrame, parentFrameAt } from "../../project/parenting";
import { KeyframeIcon, KeyframeOutlineIcon } from "../ui/icons";
import { type CameraValues, cameraCommands, panned, rolled, zoomed } from "./cameraGesture";
import { autoKeyState } from "./pathGeometry";
import { angleStep, pastDragThreshold } from "./transformGesture";

type Rect = { x: number; y: number; width: number; height: number };

type Gesture = {
  kind: "pan" | "zoom" | "roll";
  startX: number;
  startY: number;
  /** Centre du cadre, coordonnées de la fenêtre. */
  center: Point;
  start: CameraValues;
  next: CameraValues;
  view: { zoom: number; rotation: number };
  parents: ParentFrame;
  dragging: boolean;
  lastAngle: number;
  turned: number;
  /** Maj au premier mouvement d'un glissé : un seul axe. */
  axis: "x" | "y" | null;
};

/** Coins du cadre : position (fractions) et bords du crochet de visée. */
const CORNERS = [
  { u: 0, v: 0, edges: "border-t-2 border-l-2", cursor: "nwse-resize" },
  { u: 1, v: 0, edges: "border-t-2 border-r-2", cursor: "nesw-resize" },
  { u: 1, v: 1, edges: "border-b-2 border-r-2", cursor: "nwse-resize" },
  { u: 0, v: 1, edges: "border-b-2 border-l-2", cursor: "nesw-resize" },
] as const;

/** Écart de la poignée de roulis au bord haut du cadre (px CSS). */
const ROLL_OFFSET = 22;

/**
 * Cadre de la caméra choisie (0.6-C), quand c'est elle qui filme à la tête de lecture : le
 * viewer montre l'image vue par elle, le cadre en est le bord, avec des crochets de visée.
 * Glisser dans le cadre déplace l'image (un clic sans glisser choisit le calque dessous), un
 * crochet zoome, la poignée du haut tourne. Un geste = une transaction (keyframe si la propriété
 * est animée), aperçu par `show_in_viewer` pendant le geste ; Échap l'abandonne.
 */
export function CameraFrame({
  camera,
  sequence,
  cadre,
  now,
  local,
  fps,
  onPick,
}: {
  camera: ActiveCamera;
  sequence: Sequence;
  /** Cadre de l'image dans le viewer. */
  cadre: Rect;
  /** Instant de la séquence (flicks). */
  now: number;
  /** Instant dans le clip caméra (flicks), aligné sur l'image. */
  local: number;
  fps: Rational;
  onPick: (clientX: number, clientY: number) => void;
}) {
  const { t } = useTranslation();
  const gesture = useRef<Gesture | null>(null);
  const frame = useRef(0);
  const [active, setActive] = useState(false);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || !gesture.current) return;
      e.preventDefault();
      e.stopPropagation();
      gesture.current = null;
      cancelAnimationFrame(frame.current);
      setActive(false);
      void commands.showInViewer(null).catch(reportIpcError);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  const clip = camera.clip;
  const begin = (kind: Gesture["kind"], e: ReactPointerEvent<HTMLElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const tr = clip.props.transform;
    const start: CameraValues = {
      position: vecAt(tr.position, local),
      zoom: numberAt(tr.scale, local),
      rotation: numberAt(tr.rotation, local),
    };
    const box = e.currentTarget.closest("[data-camera-frame]")?.getBoundingClientRect();
    const center = box
      ? { x: box.left + box.width / 2, y: box.top + box.height / 2 }
      : { x: e.clientX, y: e.clientY };
    gesture.current = {
      kind,
      startX: e.clientX,
      startY: e.clientY,
      center,
      start,
      next: start,
      view: { zoom: camera.view.zoom, rotation: camera.view.rotation },
      parents: parentFrameAt(sequence, clip, now),
      dragging: false,
      lastAngle: (Math.atan2(e.clientY - center.y, e.clientX - center.x) * 180) / Math.PI,
      turned: 0,
      axis: null,
    };
  };

  const move = (e: ReactPointerEvent<HTMLElement>) => {
    const g = gesture.current;
    if (!g) return;
    let dx = e.clientX - g.startX;
    let dy = e.clientY - g.startY;
    if (!g.dragging) {
      if (!pastDragThreshold(dx, dy)) return;
      g.dragging = true;
      setActive(true);
      if (e.shiftKey) g.axis = Math.abs(dx) >= Math.abs(dy) ? "x" : "y";
    }
    if (g.kind === "pan") {
      if (g.axis === "x") dy = 0;
      if (g.axis === "y") dx = 0;
      const toSequence = sequence.width / cadre.width;
      g.next = {
        ...g.start,
        position: panned(g.start, g.view, g.parents, { x: dx * toSequence, y: dy * toSequence }),
      };
    } else if (g.kind === "zoom") {
      const from = { x: g.startX, y: g.startY };
      g.next = {
        ...g.start,
        zoom: zoomed(g.start.zoom, g.center, from, { x: e.clientX, y: e.clientY }),
      };
    } else {
      const angle = (Math.atan2(e.clientY - g.center.y, e.clientX - g.center.x) * 180) / Math.PI;
      g.turned += angleStep(g.lastAngle, angle);
      g.lastAngle = angle;
      g.next = { ...g.start, rotation: rolled(g.start.rotation, g.turned, e.shiftKey) };
    }
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => {
      const list = cameraCommands(clip, local, g.start, g.next);
      void commands
        .showInViewer(list.length > 0 ? { label: "", origin: "user", commands: list } : null)
        .catch(reportIpcError);
    });
  };

  const end = (e: ReactPointerEvent<HTMLElement>) => {
    const g = gesture.current;
    gesture.current = null;
    cancelAnimationFrame(frame.current);
    setActive(false);
    if (!g) return;
    if (!g.dragging) {
      // Un clic dans le cadre choisit le calque dessous, comme ailleurs dans le viewer.
      if (g.kind === "pan") onPick(e.clientX, e.clientY);
      return;
    }
    const list = cameraCommands(clip, local, g.start, g.next);
    if (list.length > 0) void run("history.cameraFrame", list);
    else void commands.showInViewer(null).catch(reportIpcError);
  };

  const autoKey = autoKeyState(clip, local, fps);
  // La poignée passe dans le cadre quand elle sortirait du viewer (image collée en haut).
  const rollInside = cadre.y < ROLL_OFFSET + 8;
  return (
    <div
      data-camera-frame
      title={t("viewer.cameraFrame")}
      className="absolute cursor-move border border-accent/50"
      style={{ left: cadre.x, top: cadre.y, width: cadre.width, height: cadre.height }}
      onPointerDown={(e) => begin("pan", e)}
      onPointerMove={move}
      onPointerUp={end}
      onPointerCancel={end}
    >
      {CORNERS.map((c) => (
        <span
          key={`${c.u}${c.v}`}
          role="presentation"
          title={t("viewer.cameraZoom")}
          onPointerDown={(e) => begin("zoom", e)}
          className={`absolute h-5 w-5 border-accent ${c.edges} before:absolute before:-inset-2 before:content-[''] transition-transform duration-(--dur-fast) ease-(--ease-out) hover:scale-110`}
          style={{
            left: c.u === 0 ? 6 : undefined,
            right: c.u === 1 ? 6 : undefined,
            top: c.v === 0 ? 6 : undefined,
            bottom: c.v === 1 ? 6 : undefined,
            cursor: c.cursor,
          }}
        />
      ))}
      {/* Point regardé : toujours au centre de l'image vue. */}
      <span
        aria-hidden
        className={`pointer-events-none absolute top-1/2 left-1/2 h-4 w-4 -translate-x-1/2 -translate-y-1/2 transition-opacity duration-(--dur-fast) ease-(--ease-out) ${active ? "opacity-100" : "opacity-60"}`}
      >
        <span className="absolute top-1/2 left-0 h-px w-full bg-accent" />
        <span className="absolute top-0 left-1/2 h-full w-px bg-accent" />
      </span>
      <span
        role="presentation"
        title={t("viewer.cameraRoll")}
        onPointerDown={(e) => begin("roll", e)}
        className="absolute left-1/2 h-3 w-3 -translate-x-1/2 cursor-grab rounded-full border border-accent bg-viewer-handle before:absolute before:-inset-1.5 before:content-[''] transition-[scale] duration-(--dur-fast) ease-(--ease-out) hover:scale-125 active:scale-110"
        style={rollInside ? { top: ROLL_OFFSET - 6 } : { top: -ROLL_OFFSET }}
      />
      {autoKey && (
        <span
          role="img"
          aria-label={t(autoKey === "on" ? "viewer.autoKeyHere" : "viewer.autoKey")}
          title={t(autoKey === "on" ? "viewer.autoKeyHere" : "viewer.autoKey")}
          className="absolute top-2 left-8 flex h-4 w-4 items-center justify-center text-accent"
        >
          {autoKey === "on" ? (
            <KeyframeIcon size={11} aria-hidden />
          ) : (
            <KeyframeOutlineIcon size={11} aria-hidden />
          )}
        </span>
      )}
    </div>
  );
}
