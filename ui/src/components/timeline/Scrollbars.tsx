import type { PointerEvent } from "react";
import { useTranslation } from "react-i18next";
import { RULER_HEIGHT } from "./geometry";
import { setView, timelineStore, useTimelineView } from "./viewState";

/**
 * Barre de défilement horizontale : montre quelle partie de la séquence est visible, et se
 * glisse. (La molette avec Maj fait la même chose, mais une barre visible se découvre seule.)
 */
export function Scrollbar({
  width,
  duration,
  controls,
}: {
  width: number;
  duration: number;
  controls: string;
}) {
  const { t } = useTranslation();
  const { view } = useTimelineView();
  const visible = width / view.pxPerSecond;
  const total = Math.max(duration * 1.1, view.scrollX + visible, visible);
  if (width === 0 || visible >= total * 0.999) return null;
  const range = total - visible;
  const scrollTo = (seconds: number) =>
    setView((v) => ({ ...v, scrollX: Math.min(range, Math.max(0, seconds)) }));
  return (
    <ScrollThumb
      vertical={false}
      controls={controls}
      length={width}
      visibleRatio={visible / total}
      position={Math.min(view.scrollX, range) / range}
      label={t("timeline.scroll")}
      onDrag={(start, px, trackPx) => scrollTo(start + (px * range) / trackPx)}
      start={() => timelineStore.get().view.scrollX}
      onStep={(pages) => scrollTo(view.scrollX + pages * visible)}
      onEnd={(end) => scrollTo(end ? range : 0)}
    />
  );
}

/** Barre verticale (audit timeline-10) : visible dès que les pistes dépassent la hauteur. */
export function VerticalScrollbar({
  height,
  contentHeight,
  controls,
}: {
  height: number;
  contentHeight: number;
  controls: string;
}) {
  const { t } = useTranslation();
  const { view } = useTimelineView();
  const viewport = height - RULER_HEIGHT;
  // Même borne que la molette : 24 px d'air sous la dernière piste.
  const range = Math.max(0, contentHeight - viewport + 24);
  if (viewport <= 0 || range <= 0) return null;
  const scrollTo = (px: number) =>
    setView((v) => ({ ...v, scrollY: Math.min(range, Math.max(0, px)) }));
  return (
    <ScrollThumb
      vertical
      controls={controls}
      length={viewport}
      visibleRatio={viewport / (viewport + range)}
      position={Math.min(view.scrollY, range) / range}
      label={t("timeline.scrollVertical")}
      onDrag={(start, px, trackPx) => scrollTo(start + (px * range) / trackPx)}
      start={() => timelineStore.get().view.scrollY}
      onStep={(pages) => scrollTo(view.scrollY + pages * viewport)}
      onEnd={(end) => scrollTo(end ? range : 0)}
    />
  );
}

/**
 * Curseur de défilement : zone de prise de 12 px (le trait visible est plus fin et s'épaissit
 * au survol), glisser à la souris, flèches, Page préc./suiv., Début et Fin au clavier.
 */
function ScrollThumb({
  vertical,
  controls,
  length,
  visibleRatio,
  position,
  label,
  start,
  onDrag,
  onStep,
  onEnd,
}: {
  vertical: boolean;
  /** Id de la zone que la barre fait défiler. */
  controls: string;
  /** Longueur de la piste du curseur (pixels). */
  length: number;
  /** Part visible du contenu (taille du curseur). */
  visibleRatio: number;
  /** Position de 0 (début) à 1 (fin). */
  position: number;
  label: string;
  /** Défilement au début du glisser. */
  start: () => number;
  /** `px` : déplacement depuis le début du glisser ; `trackPx` : course du curseur. */
  onDrag: (start: number, px: number, trackPx: number) => void;
  /** Défile de `pages` écrans (0,1 pour une flèche). */
  onStep: (pages: number) => void;
  onEnd: (end: boolean) => void;
}) {
  const thumb = Math.max(24, visibleRatio * length);
  const trackPx = Math.max(1, length - thumb);
  const offset = position * trackPx;
  const onDown = (e: PointerEvent<HTMLDivElement>) => {
    e.stopPropagation();
    const origin = vertical ? e.clientY : e.clientX;
    const from = start();
    const target = e.currentTarget;
    target.setPointerCapture(e.pointerId);
    const move = (ev: globalThis.PointerEvent) =>
      onDrag(from, (vertical ? ev.clientY : ev.clientX) - origin, trackPx);
    const up = () => {
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", up);
      target.removeEventListener("pointercancel", up);
      target.removeEventListener("lostpointercapture", up);
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", up);
    target.addEventListener("pointercancel", up);
    target.addEventListener("lostpointercapture", up);
  };
  // Flèche : un dixième d'écran ; Page préc./suiv. : presque un écran.
  const steps: Record<string, number> = {
    [vertical ? "ArrowUp" : "ArrowLeft"]: -0.1,
    [vertical ? "ArrowDown" : "ArrowRight"]: 0.1,
    PageUp: -0.9,
    PageDown: 0.9,
  };
  return (
    <div
      role="scrollbar"
      tabIndex={0}
      aria-label={label}
      aria-controls={controls}
      aria-orientation={vertical ? "vertical" : "horizontal"}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(position * 100)}
      title={label}
      onKeyDown={(e) => {
        const step = steps[e.key];
        if (step === undefined && e.key !== "Home" && e.key !== "End") return;
        e.preventDefault();
        e.stopPropagation();
        if (step !== undefined) onStep(step);
        else onEnd(e.key === "End");
      }}
      className={`group/scroll absolute cursor-grab rounded-full active:cursor-grabbing ${
        vertical ? "right-0 w-3" : "bottom-0 h-3"
      }`}
      style={
        vertical ? { top: RULER_HEIGHT + offset, height: thumb } : { left: offset, width: thumb }
      }
      onPointerDown={onDown}
    >
      <span
        aria-hidden
        className={`absolute rounded-full bg-scrollbar-thumb transition-transform duration-(--dur-fast) ease-(--ease-out) group-hover/scroll:bg-scrollbar-thumb-hover group-focus-visible/scroll:bg-scrollbar-thumb-hover ${
          vertical
            ? "inset-y-0 right-0.5 w-1.5 origin-right group-hover/scroll:scale-x-133"
            : "inset-x-0 bottom-0.5 h-1.5 origin-bottom group-hover/scroll:scale-y-133"
        }`}
      />
    </div>
  );
}
