import type { KeyboardEvent, PointerEvent } from "react";
import { useTranslation } from "react-i18next";
import { Segmented } from "../ui/Segmented";
import { Tooltip } from "../ui/Tooltip";
import {
  dockMetrics,
  dragHeight,
  holdHeight,
  nearestMode,
  settleMode,
  type TimelineMode,
  toggleTimelineMode,
  useTimelineMode,
} from "./timelineMode";

/** Segmenté « Bande | Pistes », à droite de l'en-tête de la timeline. */
export function ModeSwitch() {
  const { t } = useTranslation();
  const mode = useTimelineMode();
  return (
    <Tooltip label={t("actions.timeline.toggleMode")} actionId="timeline.toggleMode">
      <span className="shrink-0">
        <Segmented<TimelineMode>
          size="sm"
          label={t("timeline.band.mode")}
          value={mode}
          onChange={(next) => {
            if (next !== mode) settleMode(next);
          }}
          options={[
            { value: "band", label: t("timeline.band.band") },
            { value: "tracks", label: t("timeline.band.tracks") },
          ]}
        />
      </span>
    </Tooltip>
  );
}

/** Déplacement (px) sous lequel un appui sur la poignée est un clic (bascule). */
const CLICK_SLOP = 3;

/**
 * Poignée du bord haut du panneau (40 × 5, pilule) : tirée, le panneau suit le pointeur sans
 * délai ; relâchée, il se pose sur le mode le plus proche (ease-out, aucun ressort). Un clic ou
 * Entrée bascule d'un mode à l'autre.
 */
export function ModeHandle() {
  const { t } = useTranslation();
  const mode = useTimelineMode();
  const onPointerDown = (e: PointerEvent<HTMLButtonElement>) => {
    if (e.button !== 0) return;
    const metrics = dockMetrics();
    if (!metrics) return;
    e.preventDefault();
    const target = e.currentTarget;
    target.setPointerCapture(e.pointerId);
    const startY = e.clientY;
    let height = metrics.height;
    let moved = false;
    const move = (ev: globalThis.PointerEvent) => {
      if (Math.abs(ev.clientY - startY) > CLICK_SLOP) moved = true;
      if (!moved) return;
      height = dragHeight(metrics.height, ev.clientY - startY, metrics.max);
      holdHeight(height);
    };
    const up = () => {
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", up);
      target.removeEventListener("pointercancel", up);
      target.removeEventListener("lostpointercapture", up);
      if (moved) settleMode(nearestMode(height, metrics.tracks), height);
      else toggleTimelineMode();
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", up);
    target.addEventListener("pointercancel", up);
    target.addEventListener("lostpointercapture", up);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLButtonElement>) => {
    if (e.key === "ArrowUp" && mode === "band") settleMode("tracks");
    else if (e.key === "ArrowDown" && mode === "tracks") settleMode("band");
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  return (
    <Tooltip label={t("timeline.band.handle")} actionId="timeline.toggleMode">
      <button
        type="button"
        aria-label={t("timeline.band.handle")}
        // Clic = bascule ; le glisser est géré à la main (capture du pointeur).
        onClick={(e) => e.preventDefault()}
        onPointerDown={onPointerDown}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            e.stopPropagation();
            toggleTimelineMode();
          } else onKeyDown(e);
        }}
        className="group absolute top-0 left-1/2 z-20 flex h-4 w-16 -translate-x-1/2 cursor-row-resize touch-none items-center justify-center"
      >
        <span className="h-[5px] w-10 rounded-full bg-border-strong transition-colors duration-(--dur-fast) ease-(--ease-out) group-hover:bg-fg-subtle group-focus-visible:bg-accent" />
      </button>
    </Tooltip>
  );
}
