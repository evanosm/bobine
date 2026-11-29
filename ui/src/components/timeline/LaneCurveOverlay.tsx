import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { Rational } from "../../bindings";
import { useStore } from "../../lib/store";
import { animatedProps } from "../../project/animation";
import { propLabel, sameProp } from "../../project/props";
import { flicksToSeconds } from "../../time";
import { ValueGraph } from "../keyframes/GraphEditor";
import { SpeedGraph } from "../keyframes/SpeedGraph";
import { CloseIcon } from "../ui/icons";
import { Segmented } from "../ui/Segmented";
import { Tooltip } from "../ui/Tooltip";
import { LANE_HEIGHT, type Row, RULER_HEIGHT, timeToX, type View } from "./geometry";
import {
  GRAPH_PAD_X,
  LANE_GRAPH_HEIGHT,
  LANE_HEAD_HEIGHT,
  LANE_SPEED_FOOTER,
  laneCurveStore,
} from "./laneCurve";
import { rampPlace } from "./speedRamp";

/** Plus étroit, le graphe serait illisible : il garde cette largeur. */
const MIN_WIDTH = 220;

/**
 * Courbe d'une propriété posée contre sa ligne de keyframes (UX-4, voir `laneCurve.ts`) : les
 * graphes de valeur et de vitesse de l'Inspector, étalés sur tout le clip (ses bords = ceux du
 * clip sur la timeline). Mêmes gestes que dans l'Inspector (poignées, sélection partagée,
 * double-clic sur une poignée de vitesse pour taper les chiffres). Échap ou la croix ferment.
 */
export function LaneCurveOverlay({
  rows,
  view,
  height,
  fps,
}: {
  rows: Row[];
  view: View;
  height: number;
  fps: Rational;
}) {
  const { t } = useTranslation();
  const open = useStore(laneCurveStore);
  const row = open ? rows.find((r) => r.track.clips.some((c) => c.id === open.clip)) : undefined;
  const clip = row?.track.clips.find((c) => c.id === open?.clip);
  const lane = open && row ? row.lanes.findIndex((p) => sameProp(p, open.prop)) : -1;
  const animated = !!clip && !!open && animatedProps(clip).some((p) => sameProp(p, open.prop));
  const usable = lane >= 0 && animated;

  // Ligne repliée, clip supprimé ou propriété plus animée : plus rien à montrer.
  useEffect(() => {
    if (open && !usable) laneCurveStore.set(null);
  }, [open, usable]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented) laneCurveStore.set(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open]);

  if (!open || !row || !clip || !usable) return null;
  const laneTop = RULER_HEIGHT + row.top - view.scrollY + row.height + lane * LANE_HEIGHT;
  const total =
    LANE_HEAD_HEIGHT + LANE_GRAPH_HEIGHT + (open.mode === "speed" ? LANE_SPEED_FOOTER : 0);
  const x0 = timeToX(flicksToSeconds(clip.timeline_start), view) - GRAPH_PAD_X;
  const x1 = timeToX(flicksToSeconds(clip.timeline_start + clip.duration), view) + GRAPH_PAD_X;
  const place = rampPlace(
    x0,
    x1,
    laneTop,
    laneTop + LANE_HEIGHT,
    RULER_HEIGHT,
    height,
    total,
    MIN_WIDTH,
  );
  const span = { t0: 0, t1: clip.duration };

  return (
    // Clic droit dans le panneau : pas le menu de la timeline.
    <section
      aria-label={t("keyframes.graph.laneLabel", { prop: propLabel(open.prop, clip) })}
      className="float-in absolute z-20 flex flex-col overflow-hidden rounded-md bg-surface-raised shadow-[var(--shadow-float)]"
      style={{ left: place.left, top: place.top, width: place.width, height: total }}
      onContextMenu={(e) => e.stopPropagation()}
    >
      <div
        className="flex shrink-0 items-center gap-2 pr-1 pl-2.5"
        style={{ height: LANE_HEAD_HEIGHT }}
      >
        <span className="truncate text-sm text-fg">{propLabel(open.prop, clip)}</span>
        <span className="flex-1" />
        <Segmented
          label={t("keyframes.graph.mode")}
          value={open.mode}
          onChange={(mode) => laneCurveStore.set({ ...open, mode })}
          options={[
            { value: "value", label: t("keyframes.graph.modes.value") },
            { value: "speed", label: t("keyframes.graph.modes.speed") },
          ]}
        />
        <Tooltip label={t("dialogs.close")}>
          <button
            type="button"
            aria-label={t("dialogs.close")}
            className="press flex size-7 shrink-0 items-center justify-center rounded-sm text-fg-muted hover:bg-hover hover:text-fg"
            onClick={() => laneCurveStore.set(null)}
          >
            <CloseIcon size={14} />
          </button>
        </Tooltip>
      </div>
      {open.mode === "value" ? (
        <ValueGraph clip={clip} prop={open.prop} fps={fps} height={LANE_GRAPH_HEIGHT} span={span} />
      ) : (
        <SpeedGraph clip={clip} prop={open.prop} height={LANE_GRAPH_HEIGHT} span={span} />
      )}
    </section>
  );
}
