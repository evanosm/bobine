import { save } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type EncoderInfo,
  type ExportPreview_Serialize,
  type ExportRange,
  type VideoSettings_Serialize,
} from "../../bindings";
import { tk } from "../../i18n";
import { switchBack } from "../../layout/store";
import { reportIpcError } from "../../lib/ipc";
import { newId, useStore } from "../../lib/store";
import { useSequence } from "../../project/useProject";
import { secondsToFlicks } from "../../time";
import { timelineStore } from "../timeline/viewState";
import { Button, IconButton } from "../ui/Button";
import { AlertIcon, CloseIcon, FolderOpenIcon, SaveIcon } from "../ui/icons";
import { Row } from "../ui/Row";
import { Section } from "../ui/Section";
import { Tooltip } from "../ui/Tooltip";
import { Advanced } from "./ExportAdvanced";
import { ExportFraming } from "./ExportFraming";
import { ExportPresets } from "./ExportPresets";
import { ExportProgress } from "./ExportProgress";
import { ExportQueue } from "./ExportQueue";
import { clock } from "./exportPlan";
import {
  DEFAULT_TEMPLATE,
  FOLDER_KEY,
  PRESET_KEY,
  type Preset,
  presetLabel,
  readLocal,
  type Settings,
  TEMPLATE_KEY,
  writeLocal,
} from "./exportShared";
import { exportQueueStore, formatBytes, formatDuration, hasPending } from "./exportStore";

export { presetLabel };

/**
 * Écran d'export (knowledge/05), panneau principal du layout Export : un format évident en tête
 * (vignettes), le résumé de ce qui sera écrit, un seul bouton principal. Plage, nom du fichier
 * et tous les paramètres (codec, débit, loudness) sont dans la section « Avancé », repliée.
 * Un paramètre que l'encodeur
 * ou le conteneur ne gère pas est grisé avec la raison, jamais ignoré en silence.
 */
export function ExportPanel() {
  const { t, i18n } = useTranslation();
  const sequence = useSequence();
  const timeline = useStore(timelineStore);
  // Un export tourne ou attend : « Exporter » devient « Ajouter à la file ».
  const busy = hasPending(useStore(exportQueueStore));
  const [presets, setPresets] = useState<Preset[]>([]);
  const [encoders, setEncoders] = useState<EncoderInfo[] | null>(null);
  const [base, setBase] = useState<Preset | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [modified, setModified] = useState(false);
  const [preview, setPreview] = useState<ExportPreview_Serialize | null>(null);
  // La plage I/O compte d'office quand elle existe ; on la lâche d'un clic dans le billet.
  const [wholeSequence, setWholeSequence] = useState(false);
  const [template, setTemplate] = useState(() => readLocal(TEMPLATE_KEY, DEFAULT_TEMPLATE));
  const [saving, setSaving] = useState(false);
  const [presetName, setPresetName] = useState("");

  // Préréglages et encodeurs : chargés à l'ouverture (les encodeurs sont testés une fois).
  useEffect(() => {
    void commands
      .listExportPresets()
      .then((list) => {
        setPresets(list);
        // Le dernier préréglage choisi, sinon le premier de la liste.
        const start = list.find((p) => p.id === readLocal(PRESET_KEY, "")) ?? list[0] ?? null;
        setBase((current) => current ?? start);
        setSettings((current) => current ?? (start ? structuredClone(start.settings) : null));
      })
      .catch(reportIpcError);
    void commands.getExportEncoders().then(setEncoders).catch(reportIpcError);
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

  // Résumé recalculé par Rust à chaque modification des réglages OU de la séquence (durée, taille estimée,
  // problèmes) : la timeline reste modifiable pendant l'écran d'export.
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

  if (!settings) {
    return (
      <div className="flex h-full min-h-0 flex-col bg-surface">
        <h2 className="p-4 text-md font-semibold">{t("export.title")}</h2>
      </div>
    );
  }

  const update = (change: (s: Settings) => Settings) => {
    setSettings((s) => (s ? change(structuredClone(s)) : s));
    setModified(true);
  };
  const updateVideo = (change: (v: VideoSettings_Serialize) => void) =>
    update((s) => {
      if (s.video) change(s.video);
      return s;
    });

  const choosePreset = (preset: Preset) => {
    setBase(preset);
    setSettings(structuredClone(preset.settings));
    setModified(false);
    writeLocal(PRESET_KEY, preset.id);
  };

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
  const number = (value: number, digits: number) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: digits }).format(value);

  /**
   * Demande l'emplacement puis fige l'export dans la file (Rust le lance aussitôt si rien ne tourne).
   * Lancé à vide, « Exporter » revient au montage ; sinon on reste ici pour voir la file.
   */
  const queueExport = async () => {
    if (issues.length > 0) return;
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
    await commands.enqueueExport(title, settings, path, range);
    if (wasIdle) switchBack();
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
    const list = await commands.saveExportPreset(preset);
    setPresets(list);
    setBase(list.find((p) => p.id === preset.id) ?? preset);
    setModified(false);
    setSaving(false);
    setPresetName("");
  };

  const deletePreset = async (id: string) => {
    const list = await commands.deleteExportPreset(id);
    setPresets(list);
    if (base?.id === id) {
      const first = list[0];
      if (first) choosePreset(first);
    }
  };

  const audioLine = `${tk(`export.audioCodecs.${settings.audio.codec}`)} · ${settings.audio.sample_rate / 1000} kHz · ${
    settings.audio.channels === 1 ? t("export.mono") : t("export.stereo")
  }`;
  const videoLine =
    video && resolved && resolved.width > 0
      ? `${tk(`export.codecs.${video.codec}`)} · ${encoderName}${encoder?.hardware ? ` (${t("export.hardware")})` : ""}`
      : null;

  return (
    <div className="flex h-full min-h-0 flex-col bg-surface">
      <header className="flex h-12 shrink-0 items-center gap-3 border-b border-border px-4">
        <h2 className="text-md font-semibold">{t("export.title")}</h2>
        <span className="truncate text-sm text-fg-muted">{title}</span>
        <div className="flex-1" />
        <IconButton icon={CloseIcon} label={t("export.back")} onClick={switchBack} />
      </header>

      <div className="@container min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-3xl flex-col gap-4 px-5 py-5">
          <ExportPresets
            presets={presets}
            selectedId={base?.id ?? null}
            sequenceRatio={sequenceRatio}
            onChoose={choosePreset}
            onDelete={(id) => void deletePreset(id)}
          />

          {/* Résumé en billet de pellicule (encart Fondateur du site) : sombre dans les deux thèmes. */}
          <div className="film-ticket film-dark flex flex-col gap-3 px-4 pt-6 pb-4">
            <span aria-hidden className="film-perf" />
            <div className="flex items-end justify-between gap-4">
              <div className="tabular flex min-w-0 flex-col gap-0.5">
                <p className="text-sm text-fg">
                  {[
                    resolved && resolved.width > 0
                      ? `${resolved.width} × ${resolved.height}`
                      : null,
                    resolved && resolved.width > 0
                      ? `${number(resolved.fps.num / resolved.fps.den, 3)} ${t("export.units.fps")}`
                      : null,
                    resolved ? formatDuration(resolved.duration_seconds ?? 0) : "—",
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </p>
                <p className="truncate text-2xs text-fg-muted">
                  {[
                    videoLine,
                    audioLine,
                    settings.audio.loudness
                      ? t("export.loudnessSummary", { lufs: settings.audio.loudness.target_lufs })
                      : null,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </p>
                {resolved && resolved.adapted.length > 0 && (
                  <p className="text-2xs text-fg-muted">
                    {t("export.adapted.summary", {
                      encoder: encoderName,
                      changes: resolved.adapted
                        .map((field) => tk(`export.adapted.${field}`))
                        .join(", "),
                    })}
                  </p>
                )}
              </div>
              <p className="film-figure tabular shrink-0 text-2xl">
                {resolved?.estimated_bytes != null
                  ? `≈ ${formatBytes(resolved.estimated_bytes, i18n.language)}`
                  : t("export.variable")}
              </p>
            </div>

            <div className="flex items-center justify-between gap-3 border-t border-border pt-3">
              <p className="tabular min-w-0 text-sm text-fg">
                {range
                  ? t("export.range.marked", { from: rangeFrom, to: rangeTo })
                  : t("export.range.all")}
                {!hasRange && (
                  <span className="block text-2xs text-fg-muted">{t("export.range.noMarks")}</span>
                )}
              </p>
              {hasRange && (
                <Button variant="ghost" onClick={() => setWholeSequence(!wholeSequence)}>
                  {wholeSequence
                    ? t("export.range.useMarks", { from: rangeFrom, to: rangeTo })
                    : t("export.range.all")}
                </Button>
              )}
            </div>

            {video && ratioDiffers && outputRatio > 0 && (
              <div className="border-t border-border pt-3">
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

            <ExportProgress />
          </div>

          <ExportQueue />

          <div>
            <Section id="export.advanced" title={t("export.advanced")} level="advanced">
              <div className="flex flex-col gap-3 pt-1 pb-2">
                <Row label={t("export.fileName")} labelWidth="2xl" align="start" gap="md">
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
                  update={update}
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
                        if (e.key === "Enter") void savePreset();
                        if (e.key === "Escape") setSaving(false);
                      }}
                      className="h-7 min-w-0 flex-1 field px-2 text-sm outline-none"
                    />
                    <IconButton
                      icon={SaveIcon}
                      label={t("dialogs.save")}
                      onClick={() => void savePreset()}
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

          {issues.length > 0 && (
            <ul className="flex flex-col gap-1">
              {issues.map((issue) => (
                <li
                  key={`${issue.field}:${issue.code}`}
                  className="flex items-start gap-2 text-sm text-danger-fg"
                >
                  <AlertIcon size={16} className="mt-0.5 shrink-0" aria-hidden />
                  {`${tk(`export.fields.${issue.field}`)} : ${reason(issue.code)}`}
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>

      <footer className="flex h-14 shrink-0 items-center justify-end gap-2 border-t border-border-strong px-4">
        {encoders == null && (
          <span className="mr-auto text-2xs text-fg-muted">{t("export.detecting")}</span>
        )}
        {encoders != null && issues[0] && (
          <span className="mr-auto flex min-w-0 items-center gap-1.5 text-2xs text-danger-fg">
            <AlertIcon size={14} className="shrink-0" aria-hidden />
            <span className="truncate">
              {`${tk(`export.fields.${issues[0].field}`)} : ${reason(issues[0].code)}`}
            </span>
          </span>
        )}
        <Button variant="ghost" onClick={switchBack}>
          {t("export.back")}
        </Button>
        <Button
          variant="primary"
          icon={FolderOpenIcon}
          disabled={blocked}
          onClick={() => void queueExport().catch(reportIpcError)}
        >
          {t(busy ? "export.queue.add" : "export.start")}
        </Button>
      </footer>
    </div>
  );
}
