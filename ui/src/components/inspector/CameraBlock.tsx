import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Clip, Sequence } from "../../bindings";
import { tk } from "../../i18n";
import {
  cameraLinkCommands,
  cameraLinkOf,
  followsCameraSetting,
  hasCamera,
  MAX_DEPTH,
  MIN_DEPTH,
} from "../../project/camera";
import { CAMERA_PRESETS, cameraPresetCommands, presetWindow } from "../../project/cameraPresets";
import { run } from "../../project/dispatch";
import { playheadStore } from "../../project/playhead";
import { flicksToSeconds, secondsToFlicks, snapToFrame } from "../../time";
import { NumberField } from "../ui/NumberField";
import { PresetGrid, PresetThumb } from "../ui/PresetGrid";
import { Toggle } from "../ui/Toggle";
import { Tooltip } from "../ui/Tooltip";
import { endAnimationPreview, showAnimationPreview } from "./animationPreview";
import { BlockTitle } from "./FrameBlock";
import { sectionId } from "./inspectorSections";
import { type PropContext, PropField, type Selected } from "./PropField";

/** Vignette animée de chaque préréglage (mouvements connus de `animated.css`). */
const THUMBS: Record<string, string> = {
  travelling: "pan_right",
  slow_zoom: "dolly_in",
  impact_zoom: "punch_in",
  shake: "shake",
  handheld: "float",
};

/**
 * Cadre d'une caméra (0.6-C) : point regardé (X, Y), zoom, roulis, avec leurs losanges comme
 * tout calque ; puis les mouvements préréglés (une transaction, aperçu au survol).
 */
export function CameraFrameBlock({
  targets,
  sequence,
  context,
  single,
}: {
  targets: Selected[];
  sequence: Sequence;
  context: PropContext;
  single: boolean;
}) {
  const { t } = useTranslation();
  const grid = { ...context, targets, keyframes: single, compact: true };
  const camera = single ? targets[0]?.clip : undefined;
  return (
    <section data-section={sectionId("frame")} className="flex flex-col pb-6">
      <BlockTitle>{t("inspector.camera.frame")}</BlockTitle>
      <div className="grid grid-cols-2 gap-x-2">
        <PropField
          {...grid}
          prop="position"
          axis="x"
          label={t("inspector.short.x")}
          unit="px"
          defaultValue={0}
        />
        <PropField
          {...grid}
          prop="position"
          axis="y"
          label={t("inspector.short.y")}
          unit="px"
          defaultValue={0}
        />
        <PropField
          {...grid}
          prop="scale"
          label={t("inspector.camera.zoom")}
          unit="%"
          scale={100}
          min={1}
          max={10000}
          defaultValue={100}
        />
        <PropField
          {...grid}
          prop="rotation"
          label={t("inspector.short.rotation")}
          unit="°"
          step={0.1}
          precision={1}
          defaultValue={0}
        />
      </div>
      {camera && <CameraPresets camera={camera} sequence={sequence} />}
    </section>
  );
}

function CameraPresets({ camera, sequence }: { camera: Clip; sequence: Sequence }) {
  const { t } = useTranslation();
  const [last, setLast] = useState<string | null>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: une autre caméra oublie le dernier choix
  useEffect(() => {
    setLast(null);
    return endAnimationPreview;
  }, [camera.id]);

  const find = (id: string) => CAMERA_PRESETS.find((p) => p.id === id);
  const playhead = () => secondsToFlicks(snapToFrame(playheadStore.get().seconds, sequence.fps));
  const commandsFor = (id: string) => {
    const preset = find(id);
    return preset ? cameraPresetCommands(preset, camera, playhead(), sequence) : [];
  };
  const items = CAMERA_PRESETS.map((p) => ({
    id: p.id,
    label: tk(`camera.presets.${p.id}.name`),
    hint: tk(`camera.presets.${p.id}.hint`),
    thumb: <PresetThumb motion={THUMBS[p.id] ?? p.id} />,
  }));
  return (
    <div className="flex flex-col gap-2 pt-3">
      <span className="text-2xs text-fg-muted">{t("inspector.camera.moves")}</span>
      <PresetGrid
        label={t("inspector.camera.moves")}
        items={items}
        columns={5}
        active={last}
        onApply={(id) => {
          const list = commandsFor(id);
          const name = tk(`camera.presets.${id}.name`);
          void run("history.cameraPreset", list, { name }).then((ok) => ok && setLast(id));
        }}
        onPreview={(id) => {
          const preset = id ? find(id) : undefined;
          if (!id || !preset) return endAnimationPreview();
          const w = presetWindow(preset, camera, playhead(), sequence.fps);
          const start = flicksToSeconds(camera.timeline_start + w.start);
          showAnimationPreview(commandsFor(id), {
            start,
            end: start + flicksToSeconds(w.end - w.start),
          });
        }}
      />
    </div>
  );
}

/**
 * Par calque (0.6-C), seulement si la séquence a une caméra : « Fixé à l'écran » et la
 * profondeur de parallaxe. Aide en infobulle, pas de texte sous les contrôles.
 */
export function CameraFollowFields({
  targets,
  sequence,
}: {
  targets: Selected[];
  sequence: Sequence;
}) {
  const { t } = useTranslation();
  const clips = targets
    .filter((s) => followsCameraSetting(s.clip, s.track.kind))
    .map((s) => s.clip);
  if (clips.length === 0 || !hasCamera(sequence)) return null;
  const links = clips.map(cameraLinkOf);
  const fixed = links.every((l) => l.screenFixed);
  const depth = links[0]?.depth ?? 0;
  const sameDepth = links.every((l) => l.depth === depth);
  const ids = clips.map((c) => c.id);
  return (
    <div className="flex flex-col pt-2">
      <h4 className="pt-1 pb-1 text-2xs font-semibold text-fg-muted">
        {t("inspector.camera.follow")}
      </h4>
      <Tooltip label={t("inspector.camera.screenFixedHint")} side="left">
        <div>
          <Toggle
            label={t("inspector.camera.screenFixed")}
            checked={fixed}
            onChange={(on) =>
              void run("history.cameraLink", cameraLinkCommands(ids, { screenFixed: on }))
            }
          />
        </div>
      </Tooltip>
      {!fixed && (
        <Tooltip label={t("inspector.camera.depthHint")} side="left">
          <div>
            <NumberField
              label={t("inspector.camera.depth")}
              value={sameDepth ? depth : null}
              mixed={!sameDepth}
              unit=""
              step={0.1}
              precision={2}
              min={MIN_DEPTH}
              max={MAX_DEPTH}
              defaultValue={0}
              onCommit={(v) =>
                void run("history.cameraLink", cameraLinkCommands(ids, { depth: v }))
              }
            />
          </div>
        </Tooltip>
      )}
    </div>
  );
}
