import { useTranslation } from "react-i18next";
import type { Clip, Sequence } from "../../bindings";
import { mediaOf } from "../../project/clipSource";
import { run } from "../../project/dispatch";
import { parentCandidates, parentCommands } from "../../project/parenting";
import { usePausedPlayhead } from "../../project/playhead";
import { useProject } from "../../project/useProject";
import { secondsToFlicks, snapToFrame } from "../../time";
import { Row } from "../ui/Row";

const SELECT = "h-field w-full field px-2 text-sm";

/**
 * Parent d'un clip (0.5) : un nul ou un autre clip vidéo de la séquence, qu'il suit ensuite.
 * Choisir garde l'image du clip à la tête de lecture ; « Aucun » le détache sans le déplacer.
 */
export function ParentField({ clip, sequence }: { clip: Clip; sequence: Sequence }) {
  const { t } = useTranslation();
  const project = useProject();
  const { seconds } = usePausedPlayhead();
  const candidates = parentCandidates(sequence, clip);
  const current = clip.props.parent ?? "";
  if (candidates.length === 0 && !current) return null;
  // Les nuls sont numérotés dans l'ordre de la séquence : « Objet nul 1 », « Objet nul 2 ».
  const nulls = sequence.tracks
    .flatMap((track) => track.clips)
    .filter((c) => c.source.type === "null")
    .map((c) => c.id);
  const name = (c: Clip): string => {
    if (c.source.type === "null") {
      return t("inspector.parentNull", { n: nulls.indexOf(c.id) + 1 });
    }
    if (c.source.type === "text") return c.source.text.split("\n")[0] || t("text.untitled");
    const media = mediaOf(c);
    const path = project?.media.find((m) => m.id === media)?.path ?? c.id;
    return path.split(/[\\/]/).pop() ?? path;
  };
  const choose = (parent: string) => {
    const at = secondsToFlicks(snapToFrame(seconds, sequence.fps));
    const label = parent ? "history.setParent" : "history.clearParent";
    void run(label, parentCommands([clip.id], parent || null, at));
  };
  return (
    <Row label={t("inspector.parent")} labelWidth="md" className="h-row">
      <select
        aria-label={t("inspector.parent")}
        className={SELECT}
        value={current}
        onChange={(e) => choose(e.target.value)}
      >
        <option value="">{t("inspector.parentNone")}</option>
        {candidates.map((c) => (
          <option key={c.id} value={c.id}>
            {name(c)}
          </option>
        ))}
      </select>
    </Row>
  );
}
