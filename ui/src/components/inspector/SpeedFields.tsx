import { useTranslation } from "react-i18next";
import type { Clip, RetimeMode, SpeedPreset, SpeedSound } from "../../bindings";
import { tk } from "../../i18n";
import { createStore, useStore } from "../../lib/store";
import { meanRate } from "../../project/clipTiming";
import { playheadStore, quantizedSeconds, usePlayheadSelector } from "../../project/playhead";
import {
  freezeFrame,
  keepDurationStore,
  pinSpeedFrame,
  previewSpeedCurve,
  reverseClips,
  setRetime,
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
import { Button } from "../ui/Button";
import { CrosshairIcon } from "../ui/icons";
import { NumberField } from "../ui/NumberField";
import { PresetGrid } from "../ui/PresetGrid";
import { Segmented } from "../ui/Segmented";
import { Tiles } from "../ui/Tiles";
import { Toggle } from "../ui/Toggle";
import { Tooltip } from "../ui/Tooltip";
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
 * « Caler l'image » (0.6.5) : l'image de la tête de lecture devient un repère de la courbe, à
 * glisser ensuite sur un temps fort. Visible quand la tête est sur le clip.
 */
function PinButton({ clip }: { clip: Clip }) {
  const { t } = useTranslation();
  const at = usePlayheadSelector((s) => secondsToFlicks(quantizedSeconds(s, 30)));
  const local = at - clip.timeline_start;
  if (local <= 0 || local >= clip.duration) return null;
  return (
    <Tooltip label={t("speed.pinHint")}>
      <Button
        variant="ghost"
        icon={CrosshairIcon}
        className="self-start"
        onClick={() => {
          const playhead = secondsToFlicks(playheadStore.get().seconds);
          void pinSpeedFrame(clip.id, playhead, playhead);
        }}
      >
        {t("speed.pin")}
      </Button>
    </Tooltip>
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
  const keep = useStore(keepDurationStore);
  const sequence = useSequence();
  const media = clips.filter((c) => c.source.type === "media");
  const first = media[0];
  if (!first || !sequence) return null;
  const ids = media.map((c) => c.id);
  const speed = first.props.speed ?? { type: "constant" as const, rate: 1 };

  // Un arrêt sur image n'a ni vitesse ni sens : rien d'autre à régler que sa durée (timeline).
  if (speed.type === "freeze") {
    return <p className="pl-1 text-sm text-fg-muted">{t("speed.frozen")}</p>;
  }

  const percent = Math.round(meanRate(first) * 100);
  const sound: SpeedSound = first.props.speed_sound ?? "follow";
  const reversed = !!first.props.reversed;
  const rate = speed.type === "constant" ? (speed.rate ?? 1) : 1;
  const retime: RetimeMode = first.props.retime ?? "repeat";
  // Le mélange d'images ne sert qu'à une vitesse autre que 100 %, lue vers l'avant : sinon masqué.
  const retimed = !reversed && (speed.type !== "constant" || rate !== 1);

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
      <PinButton clip={first} />
      <div className="pl-1">
        <Toggle label={t("speed.keepDuration")} checked={keep} onChange={keepDurationStore.set} />
      </div>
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
      <Tiles
        label={t("speed.speed")}
        columns={5}
        active={speed.type === "constant" ? (QUICK_SPEEDS.find((q) => q === rate) ?? null) : null}
        onPick={(quick) => setSpeed(ids, quick, ripple)}
        items={QUICK_SPEEDS.map((quick) => ({
          id: quick,
          label: `${quick * 100} %`,
          content: <span className="font-mono text-2xs">{`${quick * 100} %`}</span>,
        }))}
      />
      <div className="flex items-center gap-2 pl-1">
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
      {retimed && (
        <div className="flex items-center gap-2 pl-1">
          <Tooltip label={t("speed.retimeHint")} side="left">
            <span className="w-14 shrink-0 text-sm text-fg-muted">{t("speed.retime")}</span>
          </Tooltip>
          <Segmented
            size="sm"
            label={t("speed.retime")}
            value={retime}
            onChange={(value) => setRetime(ids, value)}
            options={[
              { value: "repeat", label: t("speed.retimeRepeat") },
              { value: "blend", label: t("speed.retimeBlend") },
            ]}
          />
        </div>
      )}
      <div className="flex flex-col gap-1 pl-1">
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
