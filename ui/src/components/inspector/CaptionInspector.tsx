import { useTranslation } from "react-i18next";
import type { Clip } from "../../bindings";
import { newId, useStore } from "../../lib/store";
import { applyStyleCommand, captionStyleOf } from "../../project/captionStyles";
import { captionLines, mergeCommand, nextLine, shiftCommand } from "../../project/captions";
import { textOf } from "../../project/clipSource";
import { run } from "../../project/dispatch";
import { playheadStore } from "../../project/playhead";
import { useSequence } from "../../project/useProject";
import { secondsToFlicks } from "../../time";
import { ShiftField } from "../transcript/CaptionLines";
import { Button } from "../ui/Button";
import { LinkIcon, ScissorsIcon } from "../ui/icons";
import { CaptionStylePicker } from "./CaptionStylePicker";
import { BlockTitle } from "./FrameBlock";

/**
 * Un sous-titre (0.6.3) dans l'Inspector : scinder à la tête de lecture (les mots partent de leur
 * côté), fusionner avec le suivant, décaler toute la piste d'une image. Une transaction chacun.
 */
export function CaptionInspector({ clip }: { clip: Clip }) {
  const { t } = useTranslation();
  const sequence = useSequence();
  const playhead = useStore(playheadStore).seconds;
  const lines = captionLines(sequence);
  const line = lines.find((l) => l.clip.id === clip.id);
  const current = textOf(clip);
  if (!sequence || !line || !current) return null;
  const next = nextLine(lines, line);
  const inside = playhead > line.start && playhead < line.end && line.words.length > 1;
  return (
    <>
      <BlockTitle>{t("captions.inspectorTitle")}</BlockTitle>
      <div className="flex flex-wrap gap-1.5 pb-2">
        <Button
          icon={ScissorsIcon}
          disabled={!inside}
          onClick={() =>
            void run("history.splitCaption", [
              {
                type: "SplitClip",
                clip: clip.id,
                at: secondsToFlicks(playhead),
                new_id: newId(),
              },
            ])
          }
        >
          {t("captions.splitAtPlayhead")}
        </Button>
        <Button
          icon={LinkIcon}
          disabled={!next}
          onClick={() => next && void run("history.mergeCaptions", [mergeCommand(line, next)])}
        >
          {t("captions.merge")}
        </Button>
        <div className="flex items-center gap-2 text-2xs text-fg-muted">
          {t("captions.shift")}
          <ShiftField
            label={t("captions.shift")}
            onShift={(frames) =>
              void run("history.shiftCaptions", [shiftCommand(line.track, frames, sequence)])
            }
          />
        </div>
      </div>
      <BlockTitle>{t("captions.styles.heading")}</BlockTitle>
      <CaptionStylePicker
        active={captionStyleOf(current.style, current.caption?.highlight)}
        onPick={(id) =>
          void run("history.captionStyle", [applyStyleCommand(line.track, id, sequence)])
        }
      />
    </>
  );
}
