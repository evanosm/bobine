import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Clip, Project } from "../../bindings";
import { mediaOf } from "../../project/clipSource";
import { playheadStore } from "../../project/playhead";
import { activeSequence, projectStore } from "../../project/useProject";
import { useSelection } from "../../state/selection";
import { formatTimecode } from "../../time";
import { baseName, graphicLabel } from "./timelineModel";

/** Délai de calme de la tête de lecture avant qu'on l'annonce (pas à chaque image d'un geste). */
const POSITION_SETTLE_MS = 400;

/** Nom d'un clip pour un lecteur d'écran : le fichier du média, sinon le texte ou le type. */
export function clipName(project: Project | null, clip: Clip): string {
  const media = mediaOf(clip);
  const path = media ? project?.media.find((m) => m.id === media)?.path : undefined;
  return (path ? baseName(path) : graphicLabel(clip)) || clip.id;
}

/**
 * Région `aria-live` polie de la timeline (canvas : aucun texte pour un lecteur d'écran) :
 * annonce le clip sélectionné et la position de la tête de lecture À L'ARRÊT. Pendant la
 * lecture, rien n'est annoncé (la position changerait à chaque image).
 */
export function TimelineAnnouncer() {
  const { t } = useTranslation();
  const selection = useSelection();
  const [position, setPosition] = useState("");
  const sequence = activeSequence(projectStore.get().project);
  const fpsNum = sequence?.fps.num ?? 30;
  const fpsDen = sequence?.fps.den ?? 1;

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const update = () => {
      clearTimeout(timer);
      const { seconds, playing } = playheadStore.get();
      if (playing) {
        setPosition("");
        return;
      }
      timer = setTimeout(
        () =>
          setPosition(
            t("timeline.a11yPosition", {
              timecode: formatTimecode(seconds, { num: fpsNum, den: fpsDen }),
            }),
          ),
        POSITION_SETTLE_MS,
      );
    };
    update();
    const off = playheadStore.subscribe(update);
    return () => {
      off();
      clearTimeout(timer);
    };
  }, [t, fpsNum, fpsDen]);

  const project = projectStore.get().project;
  const clips = selection.clips;
  let selected = t("timeline.a11yNothing");
  if (clips.length === 1) {
    const clip = activeSequence(project)
      ?.tracks.flatMap((track) => track.clips)
      .find((c) => c.id === clips[0]);
    selected = clip ? t("timeline.a11yOne", { name: clipName(project, clip) }) : selected;
  } else if (clips.length > 1) {
    selected = t("timeline.a11yMany", { count: clips.length });
  }

  return (
    <p aria-live="polite" aria-atomic="true" className="sr-only">
      {selected} {position}
    </p>
  );
}
