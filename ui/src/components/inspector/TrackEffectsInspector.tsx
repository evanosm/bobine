import { useTranslation } from "react-i18next";
import type { Sequence, Track } from "../../bindings";
import { selectTrack } from "../../state/selection";
import { Button } from "../ui/Button";
import { EffectsBlock } from "./EffectsBlock";

/**
 * Effets d'une piste vidéo (0.6-F) dans l'Inspector, ouverts depuis l'en-tête de piste : la même
 * section Effets qu'un clip, appliquée à chaque clip de la piste, valeurs fixes (animer = calque
 * d'effets). Une piste verrouillée fige sa pile.
 */
export function TrackEffectsInspector({ track, sequence }: { track: Track; sequence: Sequence }) {
  const { t } = useTranslation();
  return (
    <div className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-panel py-panel">
      <header className="flex items-start justify-between gap-3 pb-5">
        <div className="flex min-w-0 flex-col gap-1">
          <h2 className="truncate text-md font-semibold text-fg" title={track.name}>
            {track.name}
          </h2>
          <p className="text-2xs text-fg-muted">
            {track.locked ? t("effects.trackLocked") : t("effects.trackScope")}
          </p>
        </div>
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
  );
}
