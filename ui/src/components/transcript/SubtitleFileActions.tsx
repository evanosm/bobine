import { useTranslation } from "react-i18next";
import { captionTracks } from "../../project/captions";
import { useSequence } from "../../project/useProject";
import { exportSubtitles, importSubtitles } from "../ai/subtitleFiles";
import { Button } from "../ui/Button";
import { DownloadIcon, FolderOpenIcon } from "../ui/icons";

/**
 * Importer et exporter des sous-titres en fichier (0.6.3). L'export prend la piste de sous-titres
 * du haut ; il n'apparaît que s'il y en a une.
 */
export function SubtitleFileActions({ className = "" }: { className?: string }) {
  const { t } = useTranslation();
  const sequence = useSequence();
  const track = captionTracks(sequence)[0];
  return (
    <div className={`flex flex-wrap items-center gap-2 ${className}`}>
      <Button
        variant="secondary"
        icon={FolderOpenIcon}
        disabled={!sequence}
        onClick={() => void importSubtitles()}
      >
        {t("captions.files.import")}
      </Button>
      {track && (
        <>
          <Button
            variant="ghost"
            icon={DownloadIcon}
            onClick={() => void exportSubtitles(track.id, "srt")}
          >
            {t("captions.files.exportSrt")}
          </Button>
          <Button
            variant="ghost"
            icon={DownloadIcon}
            onClick={() => void exportSubtitles(track.id, "vtt")}
          >
            {t("captions.files.exportVtt")}
          </Button>
        </>
      )}
    </div>
  );
}
