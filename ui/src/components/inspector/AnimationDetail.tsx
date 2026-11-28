import { useTranslation } from "react-i18next";
import { runAction } from "../../actions/registry";
import type { Clip, Sequence } from "../../bindings";
import { run } from "../../project/dispatch";
import { clearAnimation, existingRefs, useKeyframeSelection } from "../../project/keyframes";
import { playheadStore } from "../../project/playhead";
import { DEFAULT_ANIMATION } from "../../project/textPresets";
import { useSequence } from "../../project/useProject";
import { secondsToFlicks } from "../../time";
import { GraphEditor } from "../keyframes/GraphEditor";
import { SelectedEasing } from "../keyframes/SelectedEasing";
import { useTimelineView } from "../timeline/viewState";
import { Button } from "../ui/Button";
import { TrashIcon } from "../ui/icons";
import { Section } from "../ui/Section";
import { AnimationPresets, type Side } from "./AnimationPresets";
import type { MotionProp } from "./appliedRows";
import { replaceAnimationCommands } from "./entryExit";

/** Instant de la tête de lecture relatif au clip, borné à sa durée. */
function localNow(clip: Clip): number {
  const local = secondsToFlicks(playheadStore.get().seconds) - clip.timeline_start;
  return Math.min(Math.max(0, local), clip.duration);
}

/**
 * Une propriété animée (V5), dépliée depuis sa ligne : la courbe des keyframes choisies
 * (vignettes, intensité, courbe), sinon de quoi les choisir ou les montrer sous le clip, et
 * « Effacer l'animation ». Les points restent sur la timeline (décision du 2026-11-24).
 */
export function MotionDetail({ clips, prop }: { clips: Clip[]; prop: MotionProp }) {
  const { t } = useTranslation();
  const sequence = useSequence();
  const refs = existingRefs(sequence, useKeyframeSelection());
  const { expanded } = useTimelineView();
  const lanesOpen = clips.length > 0 && clips.every((c) => expanded.includes(c.id));
  return (
    <div className="flex flex-col gap-2">
      {refs.length > 0 ? (
        <SelectedEasing />
      ) : (
        <p className="text-2xs text-fg-muted">{t("easings.noSelection")}</p>
      )}
      <div className="flex flex-wrap gap-1">
        <Button variant="ghost" onClick={() => runAction("keyframes.selectClip")}>
          {t("actions.keyframes.selectClip")}
        </Button>
        <Button variant="ghost" onClick={() => runAction("keyframes.toggleLanes")}>
          {lanesOpen ? t("keyframes.hideLanes") : t("keyframes.showLanes")}
        </Button>
      </div>
      <Section id="inspector.graph" title={t("keyframes.graph.title")} level="advanced">
        <GraphEditor only={prop} />
      </Section>
      <RowTools
        removeLabel={t("inspector.clearAnimation")}
        onRemove={() => {
          for (const clip of clips) void clearAnimation(clip.id, prop, localNow(clip));
        }}
      />
    </div>
  );
}

/**
 * Entrée, sortie ou emphase, dépliée depuis sa ligne : les vignettes pour en choisir une (elle
 * REMPLACE celle de ce côté), la courbe, et « Retirer » quand une animation est posée.
 */
export function EntryExitDetail({
  clips,
  side,
  seconds,
  sequence,
}: {
  clips: Clip[];
  side: Side;
  /** Durée de l'animation posée (secondes) : ce que « Retirer » efface ; `null` : aucune. */
  seconds: number | null;
  sequence: Sequence;
}) {
  const { t } = useTranslation();
  const remove = () => {
    if (seconds === null || side === "emphasis") return;
    // Un millième de plus : la dernière keyframe de l'animation est dans la plage effacée.
    const options = { ...DEFAULT_ANIMATION, duration: seconds + 0.001 };
    const list = clips.flatMap((clip) =>
      replaceAnimationCommands(clip, "none", side, sequence.fps, options),
    );
    if (list.length > 0) void run("history.animateText", list);
  };
  return (
    <div className="flex flex-col gap-1">
      <AnimationPresets clips={clips} sequence={sequence} sides={[side]} />
      {seconds !== null && (
        <>
          <Section id="inspector.graph" title={t("keyframes.graph.title")} level="advanced">
            <GraphEditor />
          </Section>
          <RowTools removeLabel={t("inspector.stack.remove")} onRemove={remove} />
        </>
      )}
    </div>
  );
}

/** Pied du détail d'une ligne : retirer. */
export function RowTools({ onRemove, removeLabel }: { onRemove: () => void; removeLabel: string }) {
  return (
    <div className="flex items-center justify-end gap-0.5 pt-1">
      <Button variant="ghost" icon={TrashIcon} onClick={onRemove}>
        {removeLabel}
      </Button>
    </div>
  );
}
