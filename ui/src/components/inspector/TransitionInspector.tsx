import { useTranslation } from "react-i18next";
import type { Easing, Sequence, TransitionDirection, TransitionKind } from "../../bindings";
import { tk } from "../../i18n";
import { run } from "../../project/dispatch";
import { TRANSITION_PRESETS } from "../../project/easings";
import { removeTransition, TRANSITION_KINDS } from "../../project/retouch";
import { flicksToSeconds, secondsToFlicks, snapToFrame } from "../../time";
import { EasingThumbs } from "../keyframes/EasingThumbs";
import { Button } from "../ui/Button";
import { TrashIcon } from "../ui/icons";
import { NumberField } from "../ui/NumberField";
import { PropLook } from "../ui/propLook";
import { Row } from "../ui/Row";
import { Segmented } from "../ui/Segmented";
import { BlockTitle } from "./FrameBlock";

const SELECT = "h-field w-full field px-2 text-sm";
const DIRECTIONS: TransitionDirection[] = ["left", "right", "up", "down"];

/** Réglages de la transition sélectionnée (V4), à la place de ceux d'un clip. */
export function TransitionInspector({ id, sequence }: { id: string; sequence: Sequence }) {
  const { t } = useTranslation();
  const found = sequence.tracks
    .flatMap((track) => (track.transitions ?? []).map((tr) => ({ track, tr })))
    .find((x) => x.tr.id === id);
  if (!found) return null;
  const { tr, track } = found;
  const set = (change: {
    kind?: TransitionKind;
    duration?: number;
    direction?: TransitionDirection;
    easing?: Easing;
  }) =>
    void run("history.transitionParams", [
      {
        type: "SetTransitionParams",
        transition: id,
        kind: change.kind ?? null,
        duration: change.duration ?? null,
        direction: change.direction ?? null,
        easing: change.easing ?? null,
      },
    ]);
  const directional = tr.kind === "push" || tr.kind === "slide" || tr.kind === "wipe";
  return (
    <PropLook.Provider value>
      <div className="flex flex-col">
        <header className="flex h-11 items-center gap-3 pb-3">
          <h2 className="min-w-0 flex-1 truncate text-md font-semibold text-fg" title={track.name}>
            {tk(`transitions.kinds.${tr.kind}`)}
          </h2>
          <span className="shrink-0 font-mono text-2xs text-fg-subtle">
            {t("inspector.kinds.transition")}
          </span>
        </header>
        {track.kind !== "audio" && (
          <Row label={t("transitions.kind")} labelWidth="md" className="h-prop pl-1">
            <select
              aria-label={t("transitions.kind")}
              className={SELECT}
              value={tr.kind}
              onChange={(e) => set({ kind: e.target.value as TransitionKind })}
            >
              {TRANSITION_KINDS.map((kind) => (
                <option key={kind} value={kind}>
                  {tk(`transitions.kinds.${kind}`)}
                </option>
              ))}
            </select>
          </Row>
        )}
        <NumberField
          label={t("transitions.duration")}
          value={Math.round(flicksToSeconds(tr.duration) * 100) / 100}
          unit="s"
          min={0.04}
          step={0.1}
          precision={2}
          defaultValue={0.5}
          onCommit={(v) => set({ duration: secondsToFlicks(snapToFrame(v, sequence.fps)) })}
        />
        {directional && (
          <Row label={t("transitions.direction")} labelWidth="md" className="h-prop pl-1">
            <Segmented
              size="sm"
              label={t("transitions.direction")}
              value={tr.direction}
              onChange={(direction) => set({ direction })}
              options={DIRECTIONS.map((direction) => ({
                value: direction,
                label: tk(`transitions.directions.${direction}`),
              }))}
            />
          </Row>
        )}
        {track.kind !== "audio" && (
          <section className="flex flex-col pt-3">
            <BlockTitle>{t("transitions.easing")}</BlockTitle>
            <EasingThumbs
              label={t("transitions.easing")}
              presets={TRANSITION_PRESETS}
              value={tr.easing}
              onPick={(easing) => set({ easing })}
              columns={2}
            />
          </section>
        )}
        <div className="pt-4">
          <Button variant="ghost" icon={TrashIcon} onClick={() => removeTransition(id)}>
            {t("transitions.remove")}
          </Button>
        </div>
      </div>
    </PropLook.Provider>
  );
}
