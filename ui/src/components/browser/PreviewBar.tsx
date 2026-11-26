import { useTranslation } from "react-i18next";
import type { DirEntry, FileInfo } from "../../bindings";
import {
  fileAssetsVersion,
  fileInfo,
  formatDate,
  formatDuration,
  formatSize,
} from "../../browser/fileAssets";
import { isPreviewing, previewStore, togglePreview } from "../../browser/preview";
import { browserStore, setPreviewVolume } from "../../browser/store";
import { useStore } from "../../lib/store";
import { IconButton } from "../ui/Button";
import { PlayIcon, StopIcon, VolumeIcon, VolumeOffIcon } from "../ui/icons";
import { FileGlyph, Thumb, Waveform } from "./FileVisuals";

/** Lignes d'infos d'un fichier : durée, format, taille, fréquence, canaux, résolution. */
export function useInfoLines(entry: DirEntry | null, info: FileInfo | undefined) {
  const { t, i18n } = useTranslation();
  if (!entry || entry.is_dir) return [];
  const lines: { label: string; value: string }[] = [];
  const ext = entry.name.includes(".") ? (entry.name.split(".").pop() ?? "").toUpperCase() : "";
  if (info?.readable && info.duration_ms > 0) {
    lines.push({
      label: t("browser.info.duration"),
      value: formatDuration(info.duration_ms, i18n.language),
    });
  }
  const codecs = [info?.video_codec, info?.audio_codec].filter(Boolean).join(" · ");
  lines.push({ label: t("browser.info.format"), value: codecs ? `${ext} (${codecs})` : ext });
  lines.push({
    label: t("browser.info.size"),
    value: formatSize(entry.size, i18n.language, t("browser.sizeUnits").split(",")),
  });
  if (info && info.width > 0) {
    const fps = info.fps_centi > 0 ? ` · ${info.fps_centi / 100} ${t("browser.info.fps")}` : "";
    lines.push({
      label: t("browser.info.resolution"),
      value: `${info.width} × ${info.height}${fps}`,
    });
  }
  if (info && info.sample_rate > 0) {
    const khz = new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 1 }).format(
      info.sample_rate / 1000,
    );
    lines.push({ label: t("browser.info.sampleRate"), value: `${khz} kHz` });
    lines.push({
      label: t("browser.info.channelsLabel"),
      value:
        info.channels === 1
          ? t("browser.info.mono")
          : info.channels === 2
            ? t("browser.info.stereo")
            : t("browser.info.channels", { count: info.channels }),
    });
  }
  lines.push({
    label: t("browser.info.modified"),
    value: formatDate(entry.modified_ms, i18n.language),
  });
  if (info && !info.readable && entry.kind !== "other") {
    lines.push({ label: t("browser.info.status"), value: t("browser.info.unreadable") });
  }
  return lines;
}

/** Volume de la préécoute, séparé de celui du montage. */
function PreviewVolume() {
  const { t } = useTranslation();
  const volume = useStore(browserStore).config.preview_volume;
  return (
    <label
      className="flex shrink-0 items-center gap-1 text-fg-muted"
      title={t("browser.previewVolume")}
    >
      {volume === 0 ? (
        <VolumeOffIcon size={14} aria-hidden />
      ) : (
        <VolumeIcon size={14} aria-hidden />
      )}
      <input
        type="range"
        min={0}
        max={100}
        step={1}
        value={volume}
        aria-label={t("browser.previewVolume")}
        aria-valuetext={`${volume} %`}
        onChange={(e) => setPreviewVolume(Number(e.target.value))}
        className="w-16 accent-fg-muted"
      />
    </label>
  );
}

/**
 * Bas du panneau : le fichier sélectionné (lecture, forme d'onde ou vignette qui défile, infos
 * en une ligne) et le pied (nombre d'éléments, taille des vignettes, volume de préécoute).
 */
export function PreviewBar({
  entry,
  count,
  selectedCount,
  grid,
  thumbSize,
  onThumbSize,
  details,
}: {
  entry: DirEntry | null;
  count: number;
  selectedCount: number;
  grid: boolean;
  thumbSize: number;
  onThumbSize: (size: number) => void;
  /** Infos en une ligne sous le lecteur (panneau étroit, sans colonne d'infos). */
  details: boolean;
}) {
  const { t } = useTranslation();
  useStore(fileAssetsVersion);
  const preview = useStore(previewStore);
  const info = entry ? fileInfo(entry.path) : undefined;
  const lines = useInfoLines(entry, info);
  const kind = info?.kind ?? entry?.kind;
  const playable = !!entry && !entry.is_dir && info?.readable === true && kind !== "image";
  const playing = !!entry && isPreviewing(preview, entry.path);

  return (
    <div className="shrink-0 border-t border-border">
      {entry && !entry.is_dir && (
        <div className="flex items-center gap-2 px-2 pt-2">
          <IconButton
            icon={playing ? StopIcon : PlayIcon}
            label={playing ? t("browser.stop") : t("browser.play")}
            disabled={!playable || kind === "video"}
            pressed={playing}
            onClick={() => entry && togglePreview(entry.path)}
          />
          <div className="flex min-w-0 flex-1 flex-col gap-0.5">
            {kind === "audio" && info?.readable ? (
              <Waveform path={entry.path} durationMs={info.duration_ms} className="h-8 w-full" />
            ) : kind === "video" || kind === "image" ? (
              <span className="flex items-center gap-2">
                <Thumb entry={entry} info={info} height={40} className="h-10 w-16 shrink-0" />
                <span className="truncate text-sm text-fg">{entry.name}</span>
              </span>
            ) : (
              <span className="flex items-center gap-2">
                <FileGlyph entry={entry} />
                <span className="truncate text-sm text-fg">{entry.name}</span>
              </span>
            )}
            {details && lines.length > 0 && (
              <p className="tabular truncate text-2xs text-fg-muted">
                {lines
                  .filter((line) => line.value)
                  .slice(0, 5)
                  .map((line) => line.value)
                  .join(" · ")}
              </p>
            )}
          </div>
        </div>
      )}
      <div className="flex h-8 items-center gap-2 px-2 text-2xs text-fg-muted">
        <span className="tabular min-w-0 flex-1 truncate">
          {selectedCount > 1
            ? t("browser.selectedCount", { count: selectedCount, total: count })
            : t("browser.itemCount", { count })}
        </span>
        {grid && (
          <input
            type="range"
            min={48}
            max={240}
            step={4}
            value={thumbSize}
            aria-label={t("browser.thumbSize")}
            title={t("browser.thumbSize")}
            onChange={(e) => onThumbSize(Number(e.target.value))}
            className="w-20 shrink-0 accent-fg-muted"
          />
        )}
        <PreviewVolume />
      </div>
    </div>
  );
}

/** Colonne d'infos (panneau large) : aperçu en grand et toutes les infos du fichier. */
export function InfoColumn({ entry }: { entry: DirEntry | null }) {
  const { t } = useTranslation();
  useStore(fileAssetsVersion);
  const info = entry ? fileInfo(entry.path) : undefined;
  const lines = useInfoLines(entry, info);
  const kind = info?.kind ?? entry?.kind;
  return (
    <aside
      aria-label={t("browser.info.title")}
      className="hidden w-60 shrink-0 flex-col gap-3 overflow-y-auto border-l border-border p-3 @[860px]:flex"
    >
      {entry ? (
        <>
          {!entry.is_dir && (kind === "video" || kind === "image") ? (
            <Thumb entry={entry} info={info} height={120} className="aspect-video w-full" />
          ) : (
            <span className="flex aspect-video w-full items-center justify-center rounded-sm bg-bg">
              <FileGlyph entry={entry} size={28} />
            </span>
          )}
          <h3 className="text-sm font-medium break-words text-fg">{entry.name}</h3>
          <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 text-2xs">
            {lines.map((line) => (
              <div key={line.label} className="contents">
                <dt className="text-fg-muted">{line.label}</dt>
                <dd className="tabular truncate text-fg" title={line.value}>
                  {line.value}
                </dd>
              </div>
            ))}
          </dl>
        </>
      ) : (
        <p className="text-2xs text-fg-muted">{t("browser.info.none")}</p>
      )}
    </aside>
  );
}
