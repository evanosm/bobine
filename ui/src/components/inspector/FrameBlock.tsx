import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { Clip, Rational, Sequence, Track } from "../../bindings";
import { tk } from "../../i18n";
import { sourceSpan } from "../../project/clipTiming";
import { run } from "../../project/dispatch";
import { useGraphicSizes } from "../../project/graphicSizes";
import { cellOf, cellPosition, type GridCell } from "../../project/textPresets";
import { flicksToSeconds, formatTimecode } from "../../time";
import { duckUnderVoice } from "../sound/ducking";
import { Button } from "../ui/Button";
import { NumberField } from "../ui/NumberField";
import { radioKeyDown, radioTabIndex } from "../ui/radioGroup";
import { Section } from "../ui/Section";
import { Toggle } from "../ui/Toggle";
import { Tooltip } from "../ui/Tooltip";
import { BlendField } from "./BlendField";
import { CameraFollowFields, CameraFrameBlock } from "./CameraBlock";
import { CropFields } from "./CropFields";
import { MicroFadesToggle } from "./FadeFields";
import { type SelectionGroups, sectionId } from "./inspectorSections";
import { ParentField } from "./ParentField";
import { type PropContext, PropField, type Selected } from "./PropField";

import { VoiceCleanControl } from "./VoiceCleanControl";

/** Titre `.h4` d'un bloc (Scène) : petit, gris, semi-gras ; l'espace fait la hiérarchie. */
export function BlockTitle({ children, actions }: { children: ReactNode; actions?: ReactNode }) {
  return (
    <div className="flex h-8 items-center justify-between gap-2">
      <h4 className="truncate pl-1 text-2xs font-semibold text-fg-muted">{children}</h4>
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
  const textsOnly = graphics.length > 0 && graphics.length === videos.length;

  // Caméra (0.6-C) : son cadre (point regardé, zoom, roulis) et ses mouvements.
  if (videos.length > 0 && videos.every((s) => s.clip.source.type === "camera")) {
    return (
      <CameraFrameBlock targets={videos} sequence={sequence} context={context} single={single} />
    );
  }

  // Calques d'effets (0.6-F) : ni image ni cadre à eux, seule l'opacité dose leurs effets.
  if (videos.length > 0 && videos.every((s) => s.clip.source.type === "adjustment")) {
    return (
      <section data-section={sectionId("frame")} className="flex flex-col pb-4">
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
    <section data-section={sectionId("frame")} className="flex flex-col pb-4">
      {videos.length > 0 && (
        <>
          {/* Textes seuls (Scène, règle 6) : la position se choisit dans une grille 3 × 3, x et y
              à côté se glissent sur leur libellé. */}
          {textsOnly && (
            <PositionGrid
              clips={graphics}
              sequence={sequence}
              context={context}
              fields={
                <>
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
                </>
              }
            />
          )}
          <div className="flex flex-col">
            {!textsOnly && (
              <>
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
              </>
            )}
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
          {onVideoTracks.length > 0 && (
            <BlendField
              clips={onVideoTracks.filter(
                (c) => c.source.type !== "null" && c.source.type !== "adjustment",
              )}
            />
          )}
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
  withVoice,
  timing,
}: {
  groups: SelectionGroups;
  sequence: Sequence;
  context: PropContext;
  selected: Selected[];
  /** Pas de Cadre au-dessus : les informations du clip sont ici. */
  withClipFields: boolean;
  /** Nettoyage de la voix ici (sinon dans l'onglet Effets d'un son seul). */
  withVoice: boolean;
  /** Fondu et vitesse du son, en lignes `.prop`. */
  timing: ReactNode;
}) {
  const { t } = useTranslation();
  const { audios, single } = groups;
  const tracks = [...new Map(audios.map((s) => [s.track.id, s.track])).values()];
  return (
    <section data-section={sectionId("sound")} className="flex flex-col pb-4">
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
      {timing}
      {withVoice && <VoiceCleanControl clips={audios.map((s) => s.clip)} />}
      <Section id={sectionId("sound.more")} title={t("inspector.more")} level="advanced">
        <MicroFadesToggle sequence={sequence} />
        <div className="py-1 pl-1">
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
        <dl className="tabular grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 py-1 pl-1 text-2xs">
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
      <div className="pl-1">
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

/**
 * Position d'un texte en grille 3 × 3 (Scène, remplace les positions rapides) : chaque case
 * pose le calque centré ou collé à la marge de 5 % (`cellPosition`, à la taille mesurée du
 * texte), la case du calque en accent ; `fields` (x et y, glissables) à côté, en chiffres mono.
 * Une case = une transaction pour tous les textes choisis.
 */
function PositionGrid({
  clips,
  sequence,
  context,
  fields,
}: {
  clips: Clip[];
  sequence: Sequence;
  context: PropContext;
  fields: ReactNode;
}) {
  const { t } = useTranslation();
  const sizes = useGraphicSizes();
  const sizeOf = (clip: Clip) => {
    const measured = sizes.get(clip.id) ?? { width: 0, height: 0 };
    const v = context.values.get(clip.id);
    const scale = v?.scale ?? 1;
    return {
      width: measured.width * scale * Math.abs(v?.scale_xy.x ?? 1),
      height: measured.height * scale * Math.abs(v?.scale_xy.y ?? 1),
    };
  };
  const cellAt = (clip: Clip) => {
    const v = context.values.get(clip.id);
    if (!v) return null;
    return cellOf({ x: v.position.x ?? 0, y: v.position.y ?? 0 }, sequence, sizeOf(clip));
  };
  const first = clips[0];
  const active = first ? cellAt(first) : null;
  const same = clips.every((c) => {
    const cell = cellAt(c);
    return cell?.col === active?.col && cell?.row === active?.row;
  });
  const place = (cell: GridCell) =>
    void run(
      "history.setProp",
      clips.map((c) => ({
        type: "SetClipProp" as const,
        clip: c.id,
        prop: "position" as const,
        value: cellPosition(cell, sequence, sizeOf(c)),
      })),
      { prop: t("inspector.position") },
    );
  const cells = [0, 1, 2].flatMap((row) => [0, 1, 2].map((col) => ({ col, row })));
  return (
    <div className="flex items-center gap-3 pb-2">
      <div
        role="radiogroup"
        aria-label={t("inspector.position")}
        onKeyDown={radioKeyDown}
        className="grid shrink-0 grid-cols-[repeat(3,24px)] grid-rows-[repeat(3,16px)] gap-1 rounded-lg bg-field p-2"
      >
        {cells.map((cell, index) => {
          const on = same && active?.col === cell.col && active.row === cell.row;
          const name = tk(`inspector.cells.${cell.row}${cell.col}`);
          return (
            <Tooltip key={`${cell.row}${cell.col}`} label={name}>
              {/* biome-ignore lint/a11y/useSemanticElements: case de grille stylée, rôle radio explicite */}
              <button
                type="button"
                role="radio"
                aria-checked={on}
                aria-label={name}
                tabIndex={radioTabIndex(on, same && active !== null, index === 4)}
                onClick={() => place(cell)}
                className={`rounded-[5px] transition-colors duration-(--dur-fast) ease-(--ease-out) ${
                  on ? "bg-accent" : "bg-border-strong opacity-55 hover:opacity-100"
                }`}
              />
            </Tooltip>
          );
        })}
      </div>
      <div className="flex min-w-0 flex-1 flex-col [&_input]:font-mono">{fields}</div>
    </div>
  );
}
