import { useTranslation } from "react-i18next";
import { tk } from "../../i18n";
import { IconButton } from "../ui/Button";
import { TrashIcon } from "../ui/icons";
import { radioKeyDown, radioTabIndex } from "../ui/radioGroup";
import { Tooltip } from "../ui/Tooltip";
import { presetSize, ratioLabel, type Size } from "./exportFormats";
import { type Preset, presetLabel } from "./exportShared";
import { formatBytes } from "./exportStore";

/** « 16:9 · 1920×1080 » ; sans taille propre : codec et conteneur ; audio : « WAV · 48 kHz ». */
function presetDetail(preset: Preset, sequence: Size): string {
  const { container, video, audio } = preset.settings;
  if (!video) return `${container.toUpperCase()} · ${audio.sample_rate / 1000} kHz`;
  if (!video.width || !video.height) {
    return `${tk(`export.codecs.${video.codec}`)} · ${container.toUpperCase()}`;
  }
  const size = presetSize(preset, sequence);
  return size ? `${ratioLabel(size)} · ${size.width}×${size.height}` : container.toUpperCase();
}

/**
 * Formats de l'export (colonne Export) : une ligne par préréglage, bouton radio rond, taille
 * estimée à droite quand Rust sait la calculer. Un format refusé sur ce projet (vertical depuis
 * un projet horizontal) reste visible, grisé, avec quoi faire en infobulle.
 */
export function ExportFormatList({
  presets,
  selectedId,
  sequence,
  sizes,
  refused,
  onChoose,
  onDelete,
}: {
  presets: Preset[];
  selectedId: string | null;
  sequence: Size;
  /** Taille estimée en octets par préréglage ; absente = variable ou pas encore calculée. */
  sizes: Record<string, number | null>;
  refused: ReadonlySet<string>;
  onChoose: (preset: Preset) => void;
  onDelete: (id: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const hasChecked = presets.some((p) => p.id === selectedId);
  return (
    <div
      role="radiogroup"
      aria-label={t("export.presets.title")}
      onKeyDown={radioKeyDown}
      className="flex flex-col gap-1"
    >
      {presets.map((preset, index) => {
        const checked = preset.id === selectedId;
        const blocked = refused.has(preset.id);
        const bytes = sizes[preset.id];
        const row = (
          // biome-ignore lint/a11y/useSemanticElements: ligne de format entière cliquable, rôle radio explicite
          <button
            type="button"
            role="radio"
            aria-checked={checked}
            aria-disabled={blocked || undefined}
            tabIndex={radioTabIndex(checked, hasChecked, index === 0)}
            onClick={() => {
              if (!blocked) onChoose(preset);
            }}
            className={`grid w-full grid-cols-[16px_1fr_auto] items-center gap-2.5 rounded-row px-2.5 py-2 text-left transition-colors duration-(--dur-fast) ease-(--ease-out) ${
              checked
                ? "bg-field shadow-[inset_0_0_0_1px_var(--color-accent-border)]"
                : "hover:bg-hover"
            } ${blocked ? "cursor-not-allowed opacity-45" : ""}`}
          >
            <span
              aria-hidden
              className={`size-4 rounded-full ${
                checked
                  ? "shadow-[inset_0_0_0_5px_var(--color-accent)]"
                  : "shadow-[inset_0_0_0_1.5px_var(--color-border-strong)]"
              }`}
            />
            <span className="min-w-0">
              <span className="block truncate text-sm font-semibold text-fg">
                {presetLabel(preset)}
              </span>
              <span className="tabular block truncate font-mono text-2xs text-fg-subtle">
                {presetDetail(preset, sequence)}
              </span>
            </span>
            <span className="tabular font-mono text-2xs text-fg-muted">
              {bytes != null ? `≈ ${formatBytes(bytes, i18n.language)}` : ""}
            </span>
          </button>
        );
        return (
          <div key={preset.id} className="group relative">
            {blocked ? (
              <Tooltip label={t("export.frames.refused")} side="left">
                {row}
              </Tooltip>
            ) : (
              row
            )}
            {!preset.builtin && (
              <IconButton
                size="sm"
                icon={TrashIcon}
                label={t("export.presets.delete")}
                className="absolute top-1/2 right-1.5 -translate-y-1/2 bg-surface opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
                onClick={() => onDelete(preset.id)}
              />
            )}
          </div>
        );
      })}
    </div>
  );
}
