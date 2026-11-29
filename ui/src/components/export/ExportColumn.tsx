import { save } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { isTextEntry } from "../../actions/shortcuts";
import {
  commands,
  type EncoderInfo,
  type ExportPreview_Serialize,
  type ExportRange,
  type SubtitleMode,
  type VideoSettings_Serialize,
} from "../../bindings";
import { tk } from "../../i18n";
import { reportIpcError } from "../../lib/ipc";
import { newId, useStore } from "../../lib/store";
import { captionTracks } from "../../project/captions";
import { useSequence } from "../../project/useProject";
import { secondsToFlicks } from "../../time";
import { accountStore } from "../account/account";
import { canExportAndShare, checkBeforeRender } from "../share/share";
import { timelineStore } from "../timeline/viewState";
import { Button, IconButton } from "../ui/Button";
import { AlertIcon, CloseIcon, FolderOpenIcon, SaveIcon } from "../ui/icons";
import { Row } from "../ui/Row";
import { Section } from "../ui/Section";
import { Switch } from "../ui/Toggle";
import { Tooltip } from "../ui/Tooltip";
import { Advanced } from "./ExportAdvanced";
import { ExportFormatList } from "./ExportFormatList";
import { ExportFraming } from "./ExportFraming";
import { ExportQueue } from "./ExportQueue";
import { Select } from "./exportControls";
import { clock } from "./exportPlan";
import {
  chooseExportPreset,
  closeExport,
  exportSessionStore,
  refusedPresets,
  setExportPresets,
  setPresetPreviews,
  updateExportSettings,
} from "./exportSession";
import {
  DEFAULT_TEMPLATE,
  FOLDER_KEY,
  type Preset,
  presetLabel,
  readLocal,
  TEMPLATE_KEY,
  writeLocal,
} from "./exportShared";
import { exportQueueStore, formatDuration, hasPending, shareWhenDone } from "./exportStore";

/** Cible de la normalisation proposée d'un geste (YouTube, Spotify) ; le détail est dans Avancé. */
const DEFAULT_LOUDNESS = { target_lufs: -14, true_peak_dbtp: -1 };

const SUBTITLE_MODES: SubtitleMode[] = ["burned", "srt", "vtt", "none"];

/**
 * Colonne Export (0.6.1, « export sur la scène ») : elle prend la place de l'Inspector et pousse la
 * scène comme lui. Formats en boutons radio (les mêmes que les cadres dessinés sur l'image), une
 * carte des réglages courts, la file, puis « Avancé » (encodeur, débit, son, nom du fichier) : rien
 * de l'ancien écran d'export n'est perdu. Un réglage impossible est dit, jamais ignoré.
 */
export function ExportColumn() {
  const { t, i18n } = useTranslation();
  const sequence = useSequence();
  const timeline = useStore(timelineStore);
  const session = useStore(exportSessionStore);
  const account = useStore(accountStore);
  const { presets, base, settings, modified } = session;
  // Un export tourne ou attend : « Exporter » devient « Ajouter à la file ».
  const busy = hasPending(useStore(exportQueueStore));
  const [encoders, setEncoders] = useState<EncoderInfo[] | null>(null);
  const [preview, setPreview] = useState<ExportPreview_Serialize | null>(null);
  // La plage I/O compte d'office quand elle existe ; on la lâche d'un clic.
  const [wholeSequence, setWholeSequence] = useState(false);
  const [template, setTemplate] = useState(() => readLocal(TEMPLATE_KEY, DEFAULT_TEMPLATE));
  const [saving, setSaving] = useState(false);
  const [presetName, setPresetName] = useState("");

  // Les encodeurs sont testés une fois (une seconde au premier appel).
  useEffect(() => {
    void commands.getExportEncoders().then(setEncoders).catch(reportIpcError);
  }, []);

  // Échap referme la colonne (pas aussi `edit.deselect` : la sélection reste pour l'Inspector).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || isTextEntry(e.target)) return;
      if (document.querySelector("[role=menu], [role=dialog]")) return;
      e.preventDefault();
      closeExport();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  const hasRange = timeline.inPoint != null || timeline.outPoint != null;
  const range: ExportRange | null = useMemo(() => {
    if (wholeSequence || !hasRange) return null;
    const start = timeline.inPoint ?? 0;
    const end = timeline.outPoint ?? Number.MAX_SAFE_INTEGER / 705_600_000;
    return {
      start: secondsToFlicks(Math.min(start, end)),
      end: secondsToFlicks(Math.max(start, end)),
    };
  }, [wholeSequence, hasRange, timeline.inPoint, timeline.outPoint]);

  // Résumé recalculé par Rust à chaque modification des réglages OU de la séquence : la timeline
  // reste modifiable pendant l'export.
  useEffect(() => {
    if (!settings || !sequence) return;
    const timer = setTimeout(() => {
      void commands
        .previewExport(settings, range)
        .then(setPreview)
        .catch(() => setPreview(null));
    }, 120);
    return () => clearTimeout(timer);
  }, [settings, range, sequence]);

  // Chaque format tel quel : sa taille estimée et s'il est refusé (cadres grisés sur l'image).
  useEffect(() => {
    if (presets.length === 0 || !sequence) return;
    const timer = setTimeout(() => {
      void Promise.all(
        presets.map((p) =>
          commands
            .previewExport(p.settings, range)
            .then((preview) => [p.id, preview] as const)
            .catch(() => null),
        ),
      ).then((list) => {
        setPresetPreviews(
          Object.fromEntries(list.filter((entry) => entry !== null)) as Record<
            string,
            ExportPreview_Serialize
          >,
        );
      });
    }, 300);
    return () => clearTimeout(timer);
  }, [presets, range, sequence]);

  const sizes = useMemo(() => {
    const out: Record<string, number | null> = {};
    for (const [id, p] of Object.entries(session.previews)) {
      out[id] = p.resolved.estimated_bytes;
    }
    // Le format choisi et modifié : la taille de ses réglages, pas celle du préréglage.
    if (base && preview) out[base.id] = preview.resolved.estimated_bytes;
    return out;
  }, [session.previews, base, preview]);

  const sequenceSize = { width: sequence?.width ?? 0, height: sequence?.height ?? 0 };

  if (!settings) {
    return (
      <div className="flex h-full min-h-0 flex-col">
        <ColumnHeader />
      </div>
    );
  }

  const updateVideo = (change: (v: VideoSettings_Serialize) => void) =>
    updateExportSettings((s) => {
      if (s.video) change(s.video);
      return s;
    });

  const video = settings.video;
  const resolved = preview?.resolved;
  const encoder = encoders?.find((e) => e.name === (video?.encoder ?? resolved?.encoder)) ?? null;
  const encoderName = encoder?.label ?? "—";
  const issues = preview?.issues ?? [];
  const issueFor = (field: string) => issues.find((i) => i.field === field);
  const reason = (code: string) => tk(`export.issues.${code}`, { encoder: encoderName });
  const baseLabel = base ? presetLabel(base) : "";
  const title = modified ? t("export.custom", { preset: baseLabel }) : baseLabel;
  const ratioDiffers =
    !!sequence &&
    !!resolved &&
    resolved.width > 0 &&
    resolved.width * sequence.height !== resolved.height * sequence.width;
  const sequenceRatio = sequence && sequence.height > 0 ? sequence.width / sequence.height : 16 / 9;
  const outputRatio = resolved && resolved.height > 0 ? resolved.width / resolved.height : 0;
  const rangeFrom = clock(timeline.inPoint ?? 0);
  const rangeTo = timeline.outPoint != null ? clock(timeline.outPoint) : t("export.range.end");
  const blocked = issues.length > 0 || !resolved;
  const canShare = canExportAndShare(account, settings.container, !!video);
  const number = (value: number, digits: number) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: digits }).format(value);
  const loudness = settings.audio.loudness;

  /**
   * Demande l'emplacement puis fige l'export dans la file (Rust le lance aussitôt si rien ne
   * tourne). Lancé à vide, la colonne se referme : le rendu avance sur la timeline. `share` :
   * « Exporter et partager », refus du partage dit AVANT le rendu, envoi seul à la fin.
   */
  const queueExport = async (share: boolean) => {
    if (issues.length > 0) return;
    if (share && !(await checkBeforeRender(accountStore.get(), resolved?.estimated_bytes ?? null)))
      return;
    const ext = settings.container;
    const name = await commands.exportFileName(template, baseLabel);
    const folder = readLocal(FOLDER_KEY, "");
    const separator = folder.includes("\\") ? "\\" : "/";
    const path = await save({
      defaultPath: folder ? `${folder}${separator}${name}.${ext}` : `${name}.${ext}`,
      filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
    });
    if (!path) return;
    writeLocal(FOLDER_KEY, path.replace(/[\\/][^\\/]*$/, ""));
    writeLocal(TEMPLATE_KEY, template);
    const wasIdle = !busy;
    const task = await commands.enqueueExport(title, settings, path, range);
    if (share) shareWhenDone(task.id);
    if (wasIdle) closeExport();
  };

  const savePreset = async () => {
    const name = presetName.trim();
    if (!name) return;
    const preset: Preset = {
      version: 1,
      id: `user:${newId()}`,
      name,
      name_key: null,
      builtin: false,
      settings,
    };
    setExportPresets(await commands.saveExportPreset(preset), preset.id);
    setSaving(false);
    setPresetName("");
  };

  const deletePreset = async (id: string) => {
    setExportPresets(await commands.deleteExportPreset(id));
  };

  const summary = [
    resolved && resolved.width > 0 ? `${resolved.width}×${resolved.height}` : null,
    resolved && resolved.width > 0
      ? `${number(resolved.fps.num / resolved.fps.den, 3)} ${t("export.units.fps")}`
      : null,
    resolved ? formatDuration(resolved.duration_seconds ?? 0) : null,
  ]
    .filter(Boolean)
    .join(" · ");
  const encoderLine =
    video && resolved && resolved.width > 0
      ? [
          `${tk(`export.codecs.${video.codec}`)} · ${encoderName}${
            encoder?.hardware ? ` (${t("export.hardware")})` : ""
          }`,
          resolved.adapted.length > 0
            ? t("export.adapted.summary", {
                encoder: encoderName,
                changes: resolved.adapted.map((field) => tk(`export.adapted.${field}`)).join(", "),
              })
            : null,
        ]
          .filter(Boolean)
          .join(" · ")
      : `${tk(`export.audioCodecs.${settings.audio.codec}`)} · ${settings.audio.sample_rate / 1000} kHz`;

  return (
    <div className="flex h-full min-h-0 flex-col">
      <ColumnHeader />

      <div className="@container min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-panel pb-panel">
        <div className="flex flex-col gap-4">
          <ExportFormatList
            presets={presets}
            selectedId={base?.id ?? null}
            sequence={sequenceSize}
            sizes={sizes}
            refused={refusedPresets(session)}
            onChoose={chooseExportPreset}
            onDelete={(id) => void deletePreset(id).catch(reportIpcError)}
          />

          <ExportQueue />

          <Section id="export.advanced" title={t("export.advanced")} level="advanced">
            <div className="flex flex-col gap-3 pt-1 pb-2">
              <Row label={t("export.fileName")} align="start">
                <Tooltip label={t("export.fileNameHint")}>
                  <input
                    aria-label={t("export.fileName")}
                    value={template}
                    onChange={(e) => setTemplate(e.target.value)}
                    className="h-7 w-full field px-2 text-sm outline-none"
                  />
                </Tooltip>
              </Row>

              <Advanced
                settings={settings}
                encoders={encoders}
                encoder={encoder}
                update={updateExportSettings}
                issueFor={issueFor}
                reason={reason}
              />

              {saving ? (
                <div className="flex gap-1">
                  <input
                    // biome-ignore lint/a11y/noAutofocus: le champ apparaît après un clic
                    autoFocus
                    aria-label={t("export.presets.name")}
                    placeholder={t("export.presets.name")}
                    value={presetName}
                    onChange={(e) => setPresetName(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") void savePreset().catch(reportIpcError);
                      if (e.key === "Escape") setSaving(false);
                    }}
                    className="h-7 min-w-0 flex-1 field px-2 text-sm outline-none"
                  />
                  <IconButton
                    icon={SaveIcon}
                    label={t("dialogs.save")}
                    onClick={() => void savePreset().catch(reportIpcError)}
                  />
                </div>
              ) : (
                <Button
                  variant="ghost"
                  icon={SaveIcon}
                  className="self-start"
                  onClick={() => setSaving(true)}
                >
                  {t("export.presets.save")}
                </Button>
              )}
            </div>
          </Section>
        </div>
      </div>

      {/* Récap et boutons toujours visibles, la liste défile au-dessus. */}
      <footer className="flex shrink-0 flex-col gap-3 px-panel pt-2 pb-panel">
        {/* Carte des réglages courts (rayon 12) : ce qui change le fichier sans ouvrir Avancé. */}
        <div className="flex flex-col gap-0.5 rounded-lg bg-surface-raised px-3 pt-2.5 pb-1.5">
          {/* Réglages modifiés dans Avancé : le dire (la ligne cochée de la liste montre le préréglage). */}
          {modified && <span className="truncate text-sm font-medium text-fg">{title}</span>}
          {summary && (
            // Codec et encodeur (et ce qu'Auto a adapté) au survol : pas de troisième ligne.
            <Tooltip side="left" label={encoderLine}>
              <p className="tabular truncate pb-1 font-mono text-2xs text-fg-muted">{summary}</p>
            </Tooltip>
          )}
          <SwitchRow
            label={t("export.fields.audio.loudness")}
            value={
              loudness?.target_lufs != null
                ? t("export.lufs", { value: number(loudness.target_lufs, 1) })
                : null
            }
            on={loudness != null}
            onChange={(on) =>
              updateExportSettings((s) => {
                s.audio.loudness = on ? { ...DEFAULT_LOUDNESS } : null;
                return s;
              })
            }
          />
          {captionTracks(sequence).length > 0 && (
            // 0.6.3 : les sous-titres dans l'image, en fichier à côté de la vidéo, ou pas du tout.
            <div className="flex h-row items-center gap-2 text-sm text-fg-muted">
              <span className="min-w-0 flex-1 truncate">{t("export.subtitles.label")}</span>
              <div className="w-40 shrink-0">
                <Select<SubtitleMode>
                  label={t("export.subtitles.label")}
                  value={settings.subtitles}
                  options={SUBTITLE_MODES.map((mode) => ({
                    value: mode,
                    label: t(`export.subtitles.${mode}`),
                  }))}
                  onChange={(mode) =>
                    updateExportSettings((s) => {
                      s.subtitles = mode;
                      return s;
                    })
                  }
                />
              </div>
            </div>
          )}
          {hasRange && (
            <SwitchRow
              label={t("export.range.only")}
              value={`${rangeFrom} → ${rangeTo}`}
              on={!wholeSequence}
              onChange={(on) => setWholeSequence(!on)}
            />
          )}
          {video && ratioDiffers && outputRatio > 0 && (
            <div className="py-1.5">
              <ExportFraming
                sequenceRatio={sequenceRatio}
                outputRatio={outputRatio}
                mode={video.scale_mode}
                onChange={(mode) =>
                  updateVideo((x) => {
                    x.scale_mode = mode;
                  })
                }
              />
            </div>
          )}
        </div>
        {encoders == null && <p className="text-2xs text-fg-muted">{t("export.detecting")}</p>}
        {encoders != null && issues[0] && (
          <p className="flex min-w-0 items-start gap-1.5 text-2xs text-danger-fg">
            <AlertIcon size={14} className="mt-px shrink-0" aria-hidden />
            <span>{`${tk(`export.fields.${issues[0].field}`)} : ${reason(issues[0].code)}`}</span>
          </p>
        )}
        <div className="flex flex-wrap items-center justify-end gap-2">
          {canShare ? (
            // Fermer reste dans l'en-tête (et Échap) : la place va au second geste d'export.
            <Tooltip side="top" label={t("export.shareHint")}>
              <Button
                disabled={blocked}
                onClick={() => void queueExport(true).catch(reportIpcError)}
              >
                {t("export.share")}
              </Button>
            </Tooltip>
          ) : (
            <Button variant="ghost" onClick={closeExport}>
              {t("export.close")}
            </Button>
          )}
          <Button
            variant="primary"
            icon={FolderOpenIcon}
            disabled={blocked}
            onClick={() => void queueExport(false).catch(reportIpcError)}
          >
            {t(busy ? "export.queue.add" : "export.start")}
          </Button>
        </div>
      </footer>
    </div>
  );
}

function ColumnHeader() {
  const { t } = useTranslation();
  return (
    <header className="flex h-14 shrink-0 items-center gap-2 pr-2 pl-panel">
      <h2 className="flex-1 truncate text-md font-semibold">{t("export.title")}</h2>
      <IconButton icon={CloseIcon} label={t("export.close")} onClick={closeExport} />
    </header>
  );
}

/** Réglage court de la carte : libellé, valeur en chiffres, interrupteur ; toute la ligne clique. */
function SwitchRow({
  label,
  value,
  on,
  onChange,
}: {
  label: string;
  value: string | null;
  on: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      onClick={() => onChange(!on)}
      className="no-press flex h-row w-full items-center gap-2 text-left text-sm text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:text-fg"
    >
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {on && value && <span className="tabular shrink-0 font-mono text-2xs text-fg">{value}</span>}
      <Switch on={on} />
    </button>
  );
}
