import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { Clip, Rational, Sequence, Track } from "../../bindings";
import { tk } from "../../i18n";
import { sourceSpan } from "../../project/clipTiming";
import { run } from "../../project/dispatch";
import { QUICK_POSITIONS, quickPosition } from "../../project/textPresets";
import { flicksToSeconds, formatTimecode } from "../../time";
import { duckUnderVoice } from "../sound/ducking";
import { Button } from "../ui/Button";
import { NumberField } from "../ui/NumberField";
import { Section } from "../ui/Section";
import { Toggle } from "../ui/Toggle";
import { CameraFollowFields, CameraFrameBlock } from "./CameraBlock";
import { CropFields } from "./CropFields";
import { MicroFadesToggle } from "./FadeFields";
import { type SelectionGroups, sectionId } from "./inspectorSections";
import { ParentField } from "./ParentField";
import { type PropContext, PropField, type Selected } from "./PropField";
import { ChipButton } from "./styleFields";
import { VoiceCleanControl } from "./VoiceCleanControl";

/** Titre d'un bloc : la graisse et l'espace font la hiérarchie, pas une carte. */
export function BlockTitle({ children, actions }: { children: ReactNode; actions?: ReactNode }) {
  return (
    <div className="flex h-9 items-center justify-between gap-2">
      <h3 className="text-sm font-semibold text-fg">{children}</h3>
      {actions}
    </div>
  );
}

/**
 * Cadre compact (prototype Propriétés) : X, Y, Taille, Rotation en deux colonnes, Opacité sur
 * toute la largeur ; glisser sur un libellé règle la valeur, les losanges de keyframes restent
 * (décision du 2026-11-24). Le reste (largeur et hauteur, ancre, recadrage, clip) est
 * dans le dépliage local « Plus ».
 */
export function FrameBlock({
  groups,
  sequence,
  context,
  selected,
}: {
  groups: SelectionGroups;
  sequence: Sequence;
  context: PropContext;
  selected: Selected[];
}) {
  const { t } = useTranslation();
  const { videos, single } = groups;
  const common = { ...context, targets: videos, keyframes: single };
  const grid = { ...common, compact: true };
  const graphics = videos.filter((s) => s.clip.source.type === "text").map((s) => s.clip);
  const onVideoTracks = videos.filter((s) => s.track.kind === "video").map((s) => s.clip);

  // Caméra (0.6-C) : son cadre (point regardé, zoom, roulis) et ses mouvements.
  if (videos.length > 0 && videos.every((s) => s.clip.source.type === "camera")) {
    return (
      <CameraFrameBlock targets={videos} sequence={sequence} context={context} single={single} />
    );
  }

  // Calques d'effets (0.6-F) : ni image ni cadre à eux, seule l'opacité dose leurs effets.
  if (videos.length > 0 && videos.every((s) => s.clip.source.type === "adjustment")) {
    return (
      <section data-section={sectionId("frame")} className="flex flex-col pb-6">
        <BlockTitle>{t("inspector.sections.frame")}</BlockTitle>
        <PropField
          {...grid}
          prop="opacity"
          label={t("inspector.effectLayerAmount")}
          unit="%"
          scale={100}
          min={0}
          max={100}
          defaultValue={100}
        />
      </section>
    );
  }

  return (
    <section data-section={sectionId("frame")} className="flex flex-col pb-6">
      <BlockTitle>{t("inspector.sections.frame")}</BlockTitle>
      {videos.length > 0 && (
        <>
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
              label={t("inspector.short.size")}
              unit="%"
              scale={100}
              min={0}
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
          <PropField
            {...grid}
            prop="opacity"
            label={t("inspector.opacity")}
            unit="%"
            scale={100}
            min={0}
            max={100}
            defaultValue={100}
          />
          {graphics.length > 0 && <QuickPositions clips={graphics} sequence={sequence} />}
          {single && onVideoTracks.length === 1 && onVideoTracks[0] && (
            <ParentField clip={onVideoTracks[0]} sequence={sequence} />
          )}
          <CameraFollowFields targets={videos} sequence={sequence} />
        </>
      )}
      <Section id={sectionId("frame.more")} title={t("inspector.more")} level="advanced">
        {videos.length > 0 && (
          <>
            <PropField
              {...common}
              prop="scale_xy"
              axis="x"
              label={t("inspector.scaleWidth")}
              unit="%"
              scale={100}
              min={0}
              defaultValue={100}
            />
            <PropField
              {...common}
              prop="scale_xy"
              axis="y"
              label={t("inspector.scaleHeight")}
              unit="%"
              scale={100}
              min={0}
              defaultValue={100}
            />
            <PropField
              {...common}
              prop="anchor"
              axis="x"
              label={t("inspector.anchorX")}
              unit="px"
              defaultValue={0}
              keyframes={false}
            />
            <PropField
              {...common}
              prop="anchor"
              axis="y"
              label={t("inspector.anchorY")}
              unit="px"
              defaultValue={0}
              keyframes={false}
            />
            <CropFields clips={onVideoTracks} />
          </>
        )}
        <ClipFields selected={selected} fps={sequence.fps} />
      </Section>
    </section>
  );
}

/**
 * Son (prototype Propriétés) : le volume du clip (animable) et la balance de sa piste, toujours
 * là pour un son ; micro-fondus et informations du clip dans « Plus ». Les fondus, l'animation
 * du volume et les effets son sont dans la pile « Appliqué ».
 */
export function SoundBlock({
  groups,
  sequence,
  context,
  selected,
  withClipFields,
}: {
  groups: SelectionGroups;
  sequence: Sequence;
  context: PropContext;
  selected: Selected[];
  /** Pas de Cadre au-dessus : les informations du clip sont ici. */
  withClipFields: boolean;
}) {
  const { t } = useTranslation();
  const { audios, single } = groups;
  const tracks = [...new Map(audios.map((s) => [s.track.id, s.track])).values()];
  return (
    <section data-section={sectionId("sound")} className="flex flex-col pb-6">
      <BlockTitle>{t("inspector.sections.sound")}</BlockTitle>
      <PropField
        {...context}
        prop="volume_db"
        label={t("inspector.volume")}
        targets={audios}
        unit="dB"
        step={0.1}
        precision={1}
        min={-60}
        max={12}
        defaultValue={0}
        keyframes={single}
      />
      <BalanceField tracks={tracks} />
      <div className="pl-5.5">
        <VoiceCleanControl clips={audios.map((s) => s.clip)} />
      </div>
      <Section id={sectionId("sound.more")} title={t("inspector.more")} level="advanced">
        <div className="pl-5.5">
          <MicroFadesToggle sequence={sequence} />
        </div>
        <div className="pl-5.5">
          <Button onClick={duckUnderVoice}>{t("actions.audio.ducking")}</Button>
        </div>
        {withClipFields && <ClipFields selected={selected} fps={sequence.fps} />}
      </Section>
    </section>
  );
}

/** Balance des pistes des clips choisis, de -100 (gauche) à 100 (droite). */
function BalanceField({ tracks }: { tracks: Track[] }) {
  const { t } = useTranslation();
  const first = tracks[0];
  if (!first) return null;
  const pan = first.pan ?? 0;
  const same = tracks.every((tr) => (tr.pan ?? 0) === pan);
  return (
    <NumberField
      label={t("inspector.balance")}
      value={same ? Math.round(pan * 100) : null}
      unit=""
      min={-100}
      max={100}
      step={5}
      defaultValue={0}
      onCommit={(v) =>
        void run(
          "mixer.history.trackMix",
          tracks.map((tr) => ({
            type: "SetTrackState" as const,
            track: tr.id,
            muted: null,
            solo: null,
            locked: null,
            name: null,
            volume_db: null,
            pan: Math.min(1, Math.max(-1, v / 100)),
          })),
        )
      }
    />
  );
}

/** Points d'entrée et de sortie (source, timeline) et « Clip activé » (même commande que Maj+E). */
function ClipFields({ selected, fps }: { selected: Selected[]; fps: Rational }) {
  const { t } = useTranslation();
  const first = selected[0];
  if (!first) return null;
  const clip = first.clip;
  const enabled = selected.every((s) => s.clip.enabled);
  return (
    <>
      <h4 className="pt-3 pb-1 text-2xs font-semibold text-fg-muted">
        {t("inspector.sections.clip")}
      </h4>
      {selected.length === 1 && (
        <dl className="tabular grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 py-1 pl-5.5 text-2xs">
          <dt className="text-fg-muted">{t("inspector.sourceInOut")}</dt>
          <dd className="text-fg">
            {formatTimecode(flicksToSeconds(clip.source_in), fps)} →{" "}
            {formatTimecode(flicksToSeconds(clip.source_in) + sourceSpan(clip), fps)}
          </dd>
          <dt className="text-fg-muted">{t("inspector.timelineInOut")}</dt>
          <dd className="text-fg">
            {formatTimecode(flicksToSeconds(clip.timeline_start), fps)} →{" "}
            {formatTimecode(flicksToSeconds(clip.timeline_start + clip.duration), fps)}
          </dd>
        </dl>
      )}
      <div className="pl-5.5">
        <Toggle
          label={t("inspector.enabled")}
          checked={enabled}
          onChange={(on) =>
            void run(on ? "history.enable" : "history.disable", [
              {
                type: "SetClipEnabled",
                clips: selected.map((s) => s.clip.id),
                enabled: on,
              },
            ])
          }
        />
      </div>
    </>
  );
}

/** Positions rapides d'un titre ou d'une forme (en haut, au centre, tiers inférieur…). */
function QuickPositions({ clips, sequence }: { clips: Clip[]; sequence: Sequence }) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-wrap gap-1 py-1">
      {QUICK_POSITIONS.map((position) => (
        <ChipButton
          key={position}
          onClick={() =>
            void run(
              "history.setProp",
              clips.map((c) => ({
                type: "SetClipProp" as const,
                clip: c.id,
                prop: "position" as const,
                value: quickPosition(position, sequence),
              })),
              { prop: t("inspector.positionY") },
            )
          }
        >
          {tk(`text.positions.${position}`)}
        </ChipButton>
      ))}
    </div>
  );
}
