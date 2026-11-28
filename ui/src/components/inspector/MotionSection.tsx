import { useTranslation } from "react-i18next";
import type { Clip, Sequence } from "../../bindings";
import { formatNumber } from "../../lib/format";
import { fadeSeconds, meanRate, rateLabel } from "../../project/clipTiming";
import { run } from "../../project/dispatch";
import { PropDisclosure } from "../ui/PropDisclosure";
import { EntryExitDetail, RowTools } from "./AnimationDetail";
import type { AppliedRow, PinKind } from "./appliedRows";
import { FadeCurveFields, FadeFields, FadeTiles } from "./FadeFields";
import { BlockTitle } from "./FrameBlock";
import { type SelectionGroups, sectionId } from "./inspectorSections";
import { sharedChoice } from "./mixedValues";
import { SpeedFields } from "./SpeedFields";

/** Id d'une ligne fixe (`data-row`, ouverture) : celle de la pile si elle existe, sinon la même règle. */
export function timingRowId(kind: string, clips: Clip[], single: boolean): string {
  const first = clips[0];
  return `${kind}:${!single && clips.length > 1 ? "*" : (first?.id ?? "")}`;
}

/** Les clips qu'une ligne fixe règle : images (sans caméra) ou sons. */
export function timingClips(groups: SelectionGroups, kind: PinKind, sound: boolean): Clip[] {
  const pool = (sound ? groups.audios : groups.visuals).map((s) => s.clip);
  return kind === "speed"
    ? pool.filter((c) => c.source.type === "media")
    : pool.filter((c) => c.source.type !== "camera");
}

type Props = {
  groups: SelectionGroups;
  rows: AppliedRow[];
  sequence: Sequence;
  open: ReadonlySet<string>;
  onToggle: (id: string) => void;
};

/**
 * Onglet Animation (Scène) : « Entrée et sortie » en lignes `.prop` (entrée, sortie, emphase,
 * fondu, vitesse), chacune avec sa valeur et un chevron qui déplie ses vignettes. Toujours là,
 * même sans rien de posé : on choisit d'un clic au lieu de passer par un menu « Ajouter ».
 */
export function MotionSection({ groups, rows, sequence, open, onToggle }: Props) {
  const { t, i18n } = useTranslation();
  const animated = groups.visuals.map((s) => s.clip).filter((c) => c.source.type !== "camera");
  if (animated.length === 0) return null;
  const seconds = (s: number) =>
    t("inspector.stack.seconds", { value: formatNumber(s, 1, i18n.language) });
  const side = (kind: "entry" | "exit") => {
    const row = rows.find((r) => r.kind === kind);
    const id = row?.id ?? timingRowId(kind, animated, groups.single);
    const applied = row && (row.kind === "entry" || row.kind === "exit") ? row.seconds : null;
    return (
      <PropDisclosure
        rowId={id}
        label={t(`inspector.stack.kinds.${kind}`)}
        value={applied !== null ? seconds(applied) : t("inspector.none")}
        muted={applied === null}
        open={open.has(id)}
        onToggle={() => onToggle(id)}
      >
        <EntryExitDetail
          clips={animated}
          side={kind === "entry" ? "in" : "out"}
          seconds={applied}
          sequence={sequence}
        />
      </PropDisclosure>
    );
  };
  const emphasisId = timingRowId("emphasis", animated, groups.single);
  return (
    <section data-section={sectionId("animation")} className="flex flex-col pb-4">
      <BlockTitle>{t("inspector.entryExit")}</BlockTitle>
      {side("entry")}
      {side("exit")}
      <PropDisclosure
        rowId={emphasisId}
        label={t("animationPresets.emphasis")}
        value=""
        open={open.has(emphasisId)}
        onToggle={() => onToggle(emphasisId)}
      >
        <EntryExitDetail clips={animated} side="emphasis" seconds={null} sequence={sequence} />
      </PropDisclosure>
      <TimingRows
        groups={groups}
        rows={rows}
        sequence={sequence}
        open={open}
        onToggle={onToggle}
        sound={false}
      />
    </section>
  );
}

/** Fondu et vitesse en lignes `.prop` : dans Animation pour une image, dans Son pour un son. */
export function TimingRows({
  groups,
  rows,
  sequence,
  open,
  onToggle,
  sound,
}: Props & { sound: boolean }) {
  const { t, i18n } = useTranslation();
  const fadeClips = timingClips(groups, "fade", sound);
  const speedClips = timingClips(groups, "speed", sound);
  const seconds = (s: number) => formatNumber(s, 2, i18n.language);

  const fadeRow = rows.find((r) => r.kind === "fade" && r.audio === sound);
  const fadeId = fadeRow?.id ?? timingRowId("fade", fadeClips, groups.single);
  const fades = sharedChoice(
    fadeClips.map((c) => {
      const { fadeIn, fadeOut } = fadeSeconds(c);
      return `${seconds(fadeIn)} / ${seconds(fadeOut)}`;
    }),
  );
  const noFade = fadeClips.every((c) => {
    const { fadeIn, fadeOut } = fadeSeconds(c);
    return fadeIn === 0 && fadeOut === 0;
  });

  const speedRow = rows.find((r) => r.kind === "speed");
  const speedId = speedRow?.id ?? timingRowId("speed", speedClips, groups.single);
  const rate = sharedChoice(speedClips.map((c) => rateLabel(meanRate(c), i18n.language)));

  return (
    <>
      {fadeClips.length > 0 && (
        <PropDisclosure
          rowId={fadeId}
          label={t("inspector.stack.kinds.fade")}
          value={
            noFade
              ? t("inspector.noFade")
              : fades !== null
                ? t("inspector.stack.seconds", { value: fades })
                : t("inspector.mixed")
          }
          muted={noFade}
          open={open.has(fadeId)}
          onToggle={() => onToggle(fadeId)}
        >
          <FadeTiles clips={fadeClips} sequence={sequence} />
          <FadeFields clips={fadeClips} />
          <FadeCurveFields clips={fadeClips} kind={sound ? "audio" : "video"} />
          {!noFade && (
            <RowTools
              removeLabel={t("inspector.stack.remove")}
              onRemove={() => void removeFades(fadeClips.map((c) => c.id))}
            />
          )}
        </PropDisclosure>
      )}
      {speedClips.length > 0 && (
        <PropDisclosure
          rowId={speedId}
          label={t("inspector.stack.kinds.speed")}
          value={rate ?? t("inspector.mixed")}
          muted={rate === rateLabel(1, i18n.language)}
          open={open.has(speedId)}
          onToggle={() => onToggle(speedId)}
        >
          <SpeedFields clips={speedClips} />
        </PropDisclosure>
      )}
    </>
  );
}

/** Retire les deux fondus des clips : une seule étape d'annulation. */
function removeFades(clips: string[]): Promise<boolean> {
  const none = { duration: 0, curve: null };
  return run(
    "history.removeFades",
    clips.map((id) => ({
      type: "SetClipFade" as const,
      clips: [id],
      fade_in: none,
      fade_out: none,
    })),
  );
}
