import { type KeyboardEvent, type PointerEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import type { MediaRange, Rational } from "../../bindings";
import { tk } from "../../i18n";
import { run } from "../../project/dispatch";
import { seekTo, usePlayhead } from "../../project/playhead";
import { rangeToMarkedCommand, resizeRangeCommand } from "../../project/source";
import { projectStore } from "../../project/useProject";
import { flicksToSeconds, formatTimecode, secondsToFlicks, secondsToFrame } from "../../time";

/**
 * Barre du moniteur source (V1, dérush) : tout le média, la tête de lecture, les points I/O et
 * les plages favorites ou rejetées. Cliquer ou glisser y déplace la tête de lecture ; au clavier,
 * les flèches avancent d'une image (Maj : dix).
 * Les plages se distinguent aussi par leur position (au-dessus / au-dessous), pas par la seule
 * couleur (knowledge/11, accessibilité).
 *
 * Plages modifiables (audit du 2026-11-24, comme Final Cut Pro) : un clic sélectionne une plage,
 * ses bords se glissent, Suppr l'efface, un double-clic en fait les points I/O. Le bord suit le
 * pointeur sans retard ; la commande n'est envoyée qu'au relâchement (une étape d'annulation).
 */
const EDGE_PX = 6;

type EdgeDrag = { id: string; edge: "start" | "end"; seconds: number };

export function SourceScrubber({
  media,
  fps,
  duration,
  ranges,
}: {
  media: string;
  fps: Rational;
  duration: number;
  ranges: MediaRange[];
}) {
  const { t } = useTranslation();
  const { seconds } = usePlayhead();
  const [selected, setSelected] = useState<string | null>(null);
  const [drag, setDrag] = useState<EdgeDrag | null>(null);
  const percent = (time: number) =>
    `${(Math.min(Math.max(time / Math.max(duration, 1e-6), 0), 1) * 100).toFixed(3)}%`;

  const secondsAt = (e: PointerEvent<HTMLElement>, box: DOMRect) => {
    const fraction = Math.min(1, Math.max(0, (e.clientX - box.left) / Math.max(1, box.width)));
    return fraction * duration;
  };

  const seekAt = (e: PointerEvent<HTMLDivElement>) => {
    seekTo(secondsAt(e, e.currentTarget.getBoundingClientRect()));
  };

  const keyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if ((e.key === "Delete" || e.key === "Backspace") && selected) {
      e.preventDefault();
      void run("history.removeRange", [{ type: "RemoveMediaRange", media, id: selected }]);
      setSelected(null);
      return;
    }
    if (e.key === "Escape" && selected) {
      e.preventDefault();
      setSelected(null);
      return;
    }
    const direction = e.key === "ArrowLeft" ? -1 : e.key === "ArrowRight" ? 1 : 0;
    if (direction === 0 || e.altKey || e.ctrlKey || e.metaKey) return;
    // Empêche aussi les raccourcis globaux (ils ignorent un événement déjà traité).
    e.preventDefault();
    const last = Math.max(0, secondsToFrame(duration, fps) - 1);
    const frame = secondsToFrame(seconds, fps) + direction * (e.shiftKey ? 10 : 1);
    seekTo((Math.min(Math.max(0, frame), last) * fps.den) / fps.num);
  };

  /** Appui sur une plage : la sélectionne ; sur son bord, commence à le glisser. */
  const rangePointerDown = (e: PointerEvent<HTMLDivElement>, range: MediaRange) => {
    setSelected(range.id);
    const box = e.currentTarget.getBoundingClientRect();
    const nearStart = e.clientX - box.left <= EDGE_PX;
    const nearEnd = box.right - e.clientX <= EDGE_PX;
    if (!nearStart && !nearEnd) return; // un clic ailleurs sur la plage déplace la tête (barre)
    e.stopPropagation();
    const edge =
      nearStart && (!nearEnd || e.clientX - box.left < box.right - e.clientX) ? "start" : "end";
    const bar = e.currentTarget.parentElement;
    if (!bar) return;
    bar.setPointerCapture(e.pointerId);
    const barBox = bar.getBoundingClientRect();
    const at = (ev: globalThis.PointerEvent) =>
      Math.min(1, Math.max(0, (ev.clientX - barBox.left) / Math.max(1, barBox.width))) * duration;
    setDrag({ id: range.id, edge, seconds: at(e.nativeEvent) });
    const move = (ev: globalThis.PointerEvent) => setDrag({ id: range.id, edge, seconds: at(ev) });
    const up = (ev: globalThis.PointerEvent) => {
      bar.removeEventListener("pointermove", move);
      bar.removeEventListener("pointerup", up);
      bar.removeEventListener("pointercancel", up);
      setDrag(null);
      const project = projectStore.get().project;
      const command = project && resizeRangeCommand(project, media, range, edge, at(ev));
      if (command) void run("history.resizeRange", [command]);
    };
    bar.addEventListener("pointermove", move);
    bar.addEventListener("pointerup", up);
    bar.addEventListener("pointercancel", up);
  };

  const markFrom = (range: MediaRange) => {
    const project = projectStore.get().project;
    const command = project && rangeToMarkedCommand(project, media, range);
    if (command) void run("history.markHit", [command]);
  };

  return (
    <div
      role="slider"
      tabIndex={0}
      aria-label={t("viewer.sourceScrubber")}
      aria-valuemin={0}
      aria-valuemax={Math.round(duration)}
      aria-valuenow={Math.round(seconds)}
      aria-valuetext={formatTimecode(seconds, fps)}
      className="src-enter relative h-7 shrink-0 border-t border-border bg-surface"
      onKeyDown={keyDown}
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        setSelected(null);
        seekAt(e);
      }}
      onPointerMove={(e) => {
        if (!drag && e.currentTarget.hasPointerCapture(e.pointerId)) seekAt(e);
      }}
    >
      <div className="absolute inset-x-0 top-1/2 h-1 -translate-y-1/2 bg-border-strong" />
      {ranges.map((range) => {
        const live =
          drag?.id === range.id
            ? {
                ...range,
                start:
                  drag.edge === "start"
                    ? secondsToFlicksSafe(drag.seconds, range.end, true)
                    : range.start,
                end:
                  drag.edge === "end"
                    ? secondsToFlicksSafe(drag.seconds, range.start, false)
                    : range.end,
              }
            : range;
        const left = percent(flicksToSeconds(live.start));
        const width = `calc(${percent(flicksToSeconds(live.end))} - ${left})`;
        const style =
          range.kind === "marked"
            ? "top-1/2 h-1 -translate-y-1/2 bg-accent"
            : range.kind === "favorite"
              ? "top-0.5 h-1.5 rounded-sm bg-ok"
              : range.kind === "maybe"
                ? "top-0.5 h-1.5 rounded-sm bg-warning"
                : "bottom-0.5 h-1.5 rounded-sm bg-warning";
        const isSelected = selected === range.id;
        return (
          // Zone de clic sur toute la hauteur ; la barre visible est à l'intérieur. La clé de la
          // plage I/O change avec ses bords : elle « se pose » (s'épaissit puis se règle).
          // biome-ignore lint/a11y/noStaticElementInteractions: le slider parent porte le clavier (Suppr, Échap)
          <div
            key={
              range.kind === "marked" && !drag
                ? `${range.id}:${range.start}:${range.end}`
                : range.id
            }
            title={tk(`viewer.range.${range.kind}`)}
            className="absolute inset-y-0"
            style={{ left, width }}
            onPointerDown={(e) => rangePointerDown(e, range)}
            onDoubleClick={(e) => {
              e.stopPropagation();
              markFrom(range);
            }}
          >
            <div
              className={`absolute inset-x-0 ${style} ${range.kind === "marked" && !drag ? "range-flash" : ""} ${isSelected ? "ring-2 ring-accent ring-offset-1 ring-offset-surface" : ""}`}
            />
            {isSelected && (
              <>
                <span
                  aria-hidden
                  className="absolute inset-y-1 left-0 w-1 cursor-ew-resize rounded-sm bg-fg"
                />
                <span
                  aria-hidden
                  className="absolute inset-y-1 right-0 w-1 cursor-ew-resize rounded-sm bg-fg"
                />
              </>
            )}
          </div>
        );
      })}
      <div
        className="pointer-events-none absolute inset-y-0 w-0.5 -translate-x-1/2 bg-accent"
        style={{ left: percent(seconds) }}
      />
    </div>
  );
}

/** Aperçu d'un bord glissé : en secondes, borné pour ne pas passer de l'autre côté du bord fixe. */
function secondsToFlicksSafe(seconds: number, other: number, isStart: boolean): number {
  const flicks = secondsToFlicks(seconds);
  return isStart ? Math.min(flicks, other) : Math.max(flicks, other);
}
