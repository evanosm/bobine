import { useTranslation } from "react-i18next";
import type { Sequence, Track } from "../../bindings";
import { selectTrack } from "../../state/selection";
import { Button } from "../ui/Button";
import { LockIcon } from "../ui/icons";
import { PropLook } from "../ui/propLook";
import { Tooltip } from "../ui/Tooltip";
import { EffectsBlock } from "./EffectsBlock";

/**
 * Effets d'une piste vidéo (0.6-F) dans l'Inspector, ouverts depuis l'en-tête de piste : la même
 * section Effets qu'un clip, appliquée à chaque clip de la piste, valeurs fixes (animer = calque
 * d'effets). Une piste verrouillée fige sa pile. En-tête de la Scène : nom et nature sur une
 * ligne, la portée au survol.
 */
export function TrackEffectsInspector({ track, sequence }: { track: Track; sequence: Sequence }) {
  const { t } = useTranslation();
  const scope = track.locked ? t("effects.trackLocked") : t("effects.trackScope");
  return (
    <PropLook.Provider value>
      <div className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-panel py-panel">
        <header className="flex h-11 items-center gap-3 pb-3">
          <h2 className="min-w-0 flex-1 truncate text-md font-semibold text-fg" title={track.name}>
            {track.name}
          </h2>
          <Tooltip label={scope}>
            <span className="flex shrink-0 items-center gap-1 font-mono text-2xs text-fg-subtle">
              {track.locked && <LockIcon size={12} aria-label={scope} />}
              {t("inspector.kinds.track")}
            </span>
          </Tooltip>
          <Button variant="ghost" onClick={() => selectTrack(null)}>
            {t("effects.trackDone")}
          </Button>
        </header>
        <EffectsBlock
          owner={{ type: "track", track }}
          target={null}
          context={{ values: new Map(), seconds: 0, fps: sequence.fps }}
          keyframes={false}
        />
      </div>
    </PropLook.Provider>
  );
}
