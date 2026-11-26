import { useTranslation } from "react-i18next";
import type { Easing, Sequence, TransitionDirection, TransitionKind } from "../../bindings";
import { tk } from "../../i18n";
import { run } from "../../project/dispatch";
import { TRANSITION_PRESETS } from "../../project/easings";
import { removeTransition, TRANSITION_KINDS } from "../../project/retouch";
import { flicksToSeconds, secondsToFlicks, snapToFrame } from "../../time";
import { EasingThumbs } from "../keyframes/EasingThumbs";
import { Button } from "../ui/Button";
import { NumberField } from "../ui/NumberField";
import { Row } from "../ui/Row";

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
    <div className="flex flex-col gap-0.5">
      <header className="mb-2">
        <h2 className="text-md font-semibold text-fg">{tk(`transitions.kinds.${tr.kind}`)}</h2>
        <p className="text-2xs text-fg-muted">{track.name}</p>
      </header>
      <div className="flex flex-col gap-1 pt-3 pb-1.5">
        {track.kind !== "audio" && (
          <Row
            label={t("transitions.kind")}
            labelWidth="md"
            className="h-row pl-5.5"
            contentClassName="flex items-center gap-1"
          >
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
          <Row
            label={t("transitions.direction")}
            labelWidth="md"
            className="h-row pl-5.5"
            contentClassName="flex items-center gap-1"
          >
            {DIRECTIONS.map((direction) => (
              <button
                key={direction}
                type="button"
                onClick={() => set({ direction })}
                className={`press h-field flex-1 rounded-md text-2xs ${
                  tr.direction === direction
                    ? "bg-accent-solid text-accent-fg"
                    : "bg-surface-raised text-fg-muted hover:text-fg"
                }`}
              >
                {tk(`transitions.directions.${direction}`)}
              </button>
            ))}
          </Row>
        )}
        {track.kind !== "audio" && (
          <div className="flex flex-col gap-1.5 pt-1.5 pl-5.5">
            <p className="text-sm text-fg-muted">{t("transitions.easing")}</p>
            <EasingThumbs
              label={t("transitions.easing")}
              presets={TRANSITION_PRESETS}
              value={tr.easing}
              onPick={(easing) => set({ easing })}
              columns={2}
            />
          </div>
        )}
        <div className="pt-2 pl-5.5">
          <Button onClick={() => removeTransition(id)}>{t("transitions.remove")}</Button>
        </div>
      </div>
    </div>
  );
}
