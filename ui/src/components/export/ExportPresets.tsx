import { useTranslation } from "react-i18next";
import { tk } from "../../i18n";
import { IconButton } from "../ui/Button";
import { TrashIcon, WaveformIcon } from "../ui/icons";
import { type Preset, presetLabel } from "./exportShared";

/** Plus grand côté de la vignette de format, en px. */
const FRAME = 40;

/** Dimensions de la vignette : le rectangle a le rapport du format exporté (vertical, carré, 16:9). */
function frameSize(ratio: number): { width: number; height: number } {
  return ratio >= 1
    ? { width: FRAME, height: Math.round(FRAME / ratio) }
    : { width: Math.round(FRAME * ratio), height: FRAME };
}

function presetRatio(preset: Preset, sequenceRatio: number): number | null {
  const video = preset.settings.video;
  if (!video) return null;
  return video.width && video.height ? video.width / video.height : sequenceRatio;
}

function presetDetail(preset: Preset): string {
  const { container, video } = preset.settings;
  const parts = [container.toUpperCase()];
  if (video) {
    if (video.width && video.height) parts.unshift(`${video.width} × ${video.height}`);
    parts.push(tk(`export.codecs.${video.codec}`));
  }
  return parts.join(" · ");
}

/**
 * Choix du format (écran d'export) : une vignette par préréglage, au rapport de l'image exportée.
 * Le préréglage choisi est surligné ; un préréglage de l'utilisateur se supprime au survol.
 */
export function ExportPresets({
  presets,
  selectedId,
  sequenceRatio,
  onChoose,
  onDelete,
}: {
  presets: Preset[];
  selectedId: string | null;
  /** Rapport largeur / hauteur de la séquence, pour un préréglage qui garde sa taille. */
  sequenceRatio: number;
  onChoose: (preset: Preset) => void;
  onDelete: (id: string) => void;
}) {
  const { t } = useTranslation();
  return (
    <ul
      aria-label={t("export.presets.title")}
      className="grid grid-cols-2 gap-2 @lg:grid-cols-3 @3xl:grid-cols-5"
    >
      {presets.map((preset, index) => {
        const selected = selectedId === preset.id;
        const ratio = presetRatio(preset, sequenceRatio);
        return (
          <li
            key={preset.id}
            data-tour={preset.id.endsWith(":shorts") ? "preset-shorts" : undefined}
            className="group relative"
          >
            {/* Une image de pellicule par format : perforations, numéro d'image, sombre et bord
                rouge qui tourne une fois choisie (cartes d'offres du site). */}
            <button
              type="button"
              aria-pressed={selected}
              onClick={() => onChoose(preset)}
              className={`film-frame flex h-full w-full flex-col items-start gap-2 px-3 pt-6 pb-3 text-left ${
                selected ? "film-dark" : ""
              }`}
            >
              <span aria-hidden className="film-perf absolute top-2 right-9 left-3" />
              <span aria-hidden className="edge-num absolute top-[7px] right-3">
                {String(index + 1).padStart(2, "0")}
              </span>
              <span className="flex h-10 w-full items-center">
                {ratio ? (
                  <span
                    aria-hidden
                    style={frameSize(ratio)}
                    className={`rounded-sm border ${
                      selected ? "border-accent bg-accent/25" : "border-fg-subtle bg-field"
                    }`}
                  />
                ) : (
                  <WaveformIcon
                    size={28}
                    aria-hidden
                    className={selected ? "text-accent" : "text-fg-muted"}
                  />
                )}
              </span>
              <span className="min-w-0">
                <span className="block truncate text-sm font-medium text-fg">
                  {presetLabel(preset)}
                </span>
                <span className="tabular block truncate text-2xs text-fg-muted">
                  {presetDetail(preset)}
                </span>
              </span>
            </button>
            {!preset.builtin && (
              <IconButton
                size="sm"
                icon={TrashIcon}
                label={t("export.presets.delete")}
                className="absolute right-1.5 bottom-1.5 opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
                onClick={() => onDelete(preset.id)}
              />
            )}
          </li>
        );
      })}
    </ul>
  );
}
