import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { Clip, Rational } from "../../bindings";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { meanRate, rateLabel } from "../../project/clipTiming";
import { previewSpeedCurve, setSpeed, setSpeedPreset } from "../../project/retouch";
import { presetKeys, presetOf, SPEED_PRESETS, speedPath } from "../../project/speedCurves";
import { flicksToSeconds } from "../../time";
import { SpeedCurveEditor } from "../inspector/SpeedCurveEditor";
import { CloseIcon } from "../ui/icons";
import { Tooltip } from "../ui/Tooltip";
import { type Row, RULER_HEIGHT, timeToX, type View } from "./geometry";
import { RAMP_GRAPH_HEIGHT, RAMP_HEAD_HEIGHT, rampPlace, speedRampStore } from "./speedRamp";

/**
 * Courbe de vitesse posée au-dessus du clip (UX-2, voir `speedRamp.ts`) : en-tête (vitesse
 * moyenne, courbes prêtes, 100 %, fermer) puis le graphe de l'Inspector à l'échelle du clip, un
 * pourcentage sur chaque point. Glisser un point change la vitesse, la suite de la timeline suit
 * (comme le menu Vitesse). Échap ou la croix ferment.
 */
export function SpeedRampOverlay({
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
  const { t, i18n } = useTranslation();
  const id = useStore(speedRampStore);
  const found = id ? findClip(rows, id) : null;
  const clip = found?.clip;
  const usable = clip?.source.type === "media" && clip.props.speed?.type !== "freeze";

  // Clip supprimé ou figé : le panneau n'a plus d'objet.
  useEffect(() => {
    if (id && !usable) speedRampStore.set(null);
  }, [id, usable]);

  useEffect(() => {
    if (!id) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented) speedRampStore.set(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [id]);

  if (!found || !clip || !usable) return null;
  const top = RULER_HEIGHT + found.row.top - view.scrollY;
  const place = rampPlace(
    timeToX(flicksToSeconds(clip.timeline_start), view),
    timeToX(flicksToSeconds(clip.timeline_start + clip.duration), view),
    top,
    top + found.row.height,
    RULER_HEIGHT,
    height,
  );
  const ids = [clip.id];
  const active = clip.props.speed?.type === "curve" ? presetOf(clip) : null;

  return (
    // Clic droit dans le panneau : pas le menu de la timeline.
    <section
      aria-label={t("speed.curve")}
      className="float-in absolute z-20 flex flex-col overflow-hidden rounded-md bg-surface-raised shadow-[var(--shadow-float)]"
      style={{
        left: place.left,
        top: place.top,
        width: place.width,
        height: RAMP_GRAPH_HEIGHT + RAMP_HEAD_HEIGHT,
      }}
      onContextMenu={(e) => e.stopPropagation()}
    >
      <div
        className="flex shrink-0 items-center gap-1 pr-1 pl-2.5"
        style={{ height: RAMP_HEAD_HEIGHT }}
      >
        <span className="truncate text-sm text-fg">{t("speed.speed")}</span>
        <span className="tabular text-sm text-fg-muted">
          {rateLabel(Math.round(meanRate(clip) * 100) / 100, i18n.language)}
        </span>
        <span className="flex-1" />
        {SPEED_PRESETS.map((p) => (
          <Tooltip key={p.id} label={tk(`speed.tiles.${p.id}`)}>
            <button
              type="button"
              aria-label={tk(`speed.tiles.${p.id}`)}
              aria-pressed={active === p.id}
              className="press flex size-7 items-center justify-center rounded-sm text-fg-muted hover:bg-hover hover:text-fg aria-pressed:text-accent"
              onClick={() => setSpeedPreset(ids, p.id, true)}
              onPointerEnter={() => previewSpeedCurve(ids, { preset: p.id }, true)}
              onPointerLeave={() => previewSpeedCurve(ids, null, true)}
            >
              <svg viewBox="0 0 30 16" className="h-3.5 w-6.5" aria-hidden>
                <path
                  d={speedPath(presetKeys(p.id), 30, 16, 2)}
                  className="fill-none stroke-current"
                  strokeWidth={1.5}
                />
              </svg>
            </button>
          </Tooltip>
        ))}
        <Tooltip label={t("speed.normal")}>
          <button
            type="button"
            className="press h-7 shrink-0 rounded-sm px-1.5 text-sm text-fg-muted tabular hover:bg-hover hover:text-fg"
            onClick={() => setSpeed(ids, 1, true)}
          >
            {rateLabel(1, i18n.language)}
          </button>
        </Tooltip>
        <Tooltip label={t("dialogs.close")}>
          <button
            type="button"
            aria-label={t("dialogs.close")}
            className="press flex size-7 shrink-0 items-center justify-center rounded-sm text-fg-muted hover:bg-hover hover:text-fg"
            onClick={() => speedRampStore.set(null)}
          >
            <CloseIcon size={14} />
          </button>
        </Tooltip>
      </div>
      <SpeedCurveEditor
        clip={clip}
        clipIds={ids}
        ripple
        fps={fps}
        height={RAMP_GRAPH_HEIGHT}
        pointLabels
      />
    </section>
  );
}

function findClip(rows: Row[], id: string): { clip: Clip; row: Row } | null {
  for (const row of rows) {
    const clip = row.track.clips.find((c) => c.id === id);
    if (clip) return { clip, row };
  }
  return null;
}
