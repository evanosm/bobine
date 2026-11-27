import { useTranslation } from "react-i18next";
import type { Clip, SpeedPreset, SpeedSound } from "../../bindings";
import { tk } from "../../i18n";
import { createStore, useStore } from "../../lib/store";
import { meanRate } from "../../project/clipTiming";
import { playheadStore } from "../../project/playhead";
import {
  freezeFrame,
  previewSpeedCurve,
  reverseClips,
  setSpeed,
  setSpeedKeyframes,
  setSpeedPreset,
  setSpeedSound,
} from "../../project/retouch";
import {
  freezePath,
  presetKeys,
  presetOf,
  SPEED_PRESETS,
  speedPath,
} from "../../project/speedCurves";
import { useSequence } from "../../project/useProject";
import { secondsToFlicks } from "../../time";
import { NumberField } from "../ui/NumberField";
import { PresetGrid } from "../ui/PresetGrid";
import { Segmented } from "../ui/Segmented";
import { Toggle } from "../ui/Toggle";
import { SpeedCurveEditor } from "./SpeedCurveEditor";

/** Mode ripple du changement de vitesse : la suite suit (par défaut) ou non. */
const rippleStore = createStore(true);

const QUICK_SPEEDS = [0.25, 0.5, 1, 2, 4];

/** Vignettes : les préréglages de courbe, une courbe libre, puis l'arrêt sur image. */
type Tile = SpeedPreset | "custom" | "freeze";

const THUMB = { w: 60, h: 36, pad: 4 };

function CurveThumb({ d }: { d: string }) {
  return (
    <svg viewBox={`0 0 ${THUMB.w} ${THUMB.h}`} className="h-auto w-full" aria-hidden>
      <line
        x1={THUMB.pad}
        x2={THUMB.w - THUMB.pad}
        y1={THUMB.h / 2}
        y2={THUMB.h / 2}
        strokeDasharray="2 2"
        className="stroke-border"
      />
      <path d={d} className="fill-none stroke-current" strokeWidth={1.5} />
    </svg>
  );
}

/**
 * Vitesse (V4, E1), dépliée depuis sa ligne de la pile : préréglages de courbe posés d'un clic
 * (aperçu au survol dans le viewer), la courbe éditable, la vitesse constante, le son pendant
 * la vitesse, la lecture inverse et le mode ripple.
 */
export function SpeedFields({ clips }: { clips: Clip[] }) {
  const { t } = useTranslation();
  const ripple = useStore(rippleStore);
  const sequence = useSequence();
  const media = clips.filter((c) => c.source.type === "media");
  const first = media[0];
  if (!first || !sequence) return null;
  const ids = media.map((c) => c.id);
  const speed = first.props.speed ?? { type: "constant" as const, rate: 1 };

  // Un arrêt sur image n'a ni vitesse ni sens : rien d'autre à régler que sa durée (timeline).
  if (speed.type === "freeze") {
    return <p className="pl-5.5 text-sm text-fg-muted">{t("speed.frozen")}</p>;
  }

  const percent = Math.round(meanRate(first) * 100);
  const sound: SpeedSound = first.props.speed_sound ?? "follow";
  const reversed = !!first.props.reversed;
  const rate = speed.type === "constant" ? (speed.rate ?? 1) : 1;

  const tiles: { id: Tile; d: string }[] = [
    ...SPEED_PRESETS.map((p) => ({
      id: p.id,
      d: speedPath(presetKeys(p.id), THUMB.w, THUMB.h, THUMB.pad),
    })),
    {
      id: "custom",
      d: speedPath(
        [
          { time: 0, value: rate, easing: { type: "linear" } },
          { time: 1, value: rate, easing: { type: "linear" } },
        ],
        THUMB.w,
        THUMB.h,
        THUMB.pad,
      ),
    },
    { id: "freeze", d: freezePath(THUMB.w, THUMB.h, THUMB.pad) },
  ];

  const apply = (id: string) => {
    const tile = id as Tile;
    if (tile === "freeze") {
      freezeFrame(first, secondsToFlicks(playheadStore.get().seconds));
      return;
    }
    if (tile === "custom") {
      // Courbe libre : deux points à la vitesse actuelle, à façonner dans l'éditeur.
      void setSpeedKeyframes(
        ids,
        [
          { time: 0, value: rate, easing: { type: "ease_in_out" } },
          { time: first.duration, value: rate, easing: { type: "ease_in_out" } },
        ],
        ripple,
      );
      return;
    }
    setSpeedPreset(ids, tile, ripple);
  };
  const preview = (id: string | null) => {
    const tile = id as Tile | null;
    previewSpeedCurve(
      ids,
      tile && tile !== "freeze" && tile !== "custom" ? { preset: tile } : null,
      ripple,
    );
  };
  const active: Tile | null = speed.type === "curve" ? (presetOf(first) ?? "custom") : null;

  return (
    <>
      <PresetGrid
        label={t("speed.presets")}
        columns={3}
        items={tiles.map((tile) => ({
          id: tile.id,
          label: tk(`speed.tiles.${tile.id}`),
          hint: tk(`speed.tiles.${tile.id}Hint`),
          thumb: <CurveThumb d={tile.d} />,
        }))}
        active={active}
        onApply={apply}
        onPreview={preview}
      />
      {speed.type === "curve" && (
        <SpeedCurveEditor clip={first} clipIds={ids} ripple={ripple} fps={sequence.fps} />
      )}
      <NumberField
        label={t("speed.speed")}
        value={percent}
        unit="%"
        min={10}
        max={1000}
        step={5}
        defaultValue={100}
        onCommit={(v) => setSpeed(ids, Math.min(10, Math.max(0.1, v / 100)), ripple)}
      />
      <div className="flex gap-1 pl-5.5">
        {QUICK_SPEEDS.map((quick) => (
          <button
            key={quick}
            type="button"
            onClick={() => setSpeed(ids, quick, ripple)}
            className={`h-field flex-1 rounded-md text-2xs tabular ${
              speed.type === "constant" && rate === quick
                ? "bg-accent-solid text-accent-fg"
                : "bg-surface-raised text-fg-muted hover:text-fg"
            }`}
          >
            {`${quick * 100} %`}
          </button>
        ))}
      </div>
      <div className="flex items-center gap-2 pl-5.5">
        <span className="w-14 shrink-0 text-sm text-fg-muted">{t("speed.sound")}</span>
        <Segmented
          size="sm"
          label={t("speed.sound")}
          value={sound}
          onChange={(value) => setSpeedSound(ids, value)}
          options={[
            { value: "follow", label: t("speed.soundFollow") },
            { value: "mute", label: t("speed.soundMute") },
          ]}
        />
      </div>
      <div className="flex flex-col gap-1 pl-5.5">
        <Toggle
          label={t("speed.reverse")}
          checked={reversed}
          onChange={(on) => reverseClips(ids, on)}
        />
        <Toggle label={t("speed.ripple")} checked={ripple} onChange={rippleStore.set} />
      </div>
    </>
  );
}
