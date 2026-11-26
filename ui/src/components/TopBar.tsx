import { useState } from "react";
import { useTranslation } from "react-i18next";
import { actionsVersion } from "../actions/registry";
import { bindingsStore, formatCombo, IS_WINDOWS } from "../actions/shortcuts";
import { paletteOpen } from "../actions/useAppActions";
import { pluginTasksStore } from "../extensions/pluginTasks";
import {
  layoutStore,
  saveNamedLayout,
  switchBack,
  switchWorkspace,
  useLayout,
} from "../layout/store";
import { useStore } from "../lib/store";
import { lastBackupStore } from "../project/autosave";
import { formatRate, sizeLabel } from "../project/compositions";
import { homeStore } from "../project/files";
import { useProjectStatus, useSequence } from "../project/useProject";
import { AccountMenu } from "./account/AccountMenu";
import { aiSettingsOpen, mcpStatusStore } from "./ai/agent";
import { compositionDialogStore } from "./composition/CompositionDialog";
import { cancelExportTask, exportQueueStore, queueSummary } from "./export/exportStore";
import { ProjectCover, ProjectMeta } from "./ProjectIdentity";
import { AppMenu, useLayoutActions } from "./TopBarMenu";
import { UndoControls } from "./UndoControls";
import { ActionItem } from "./ui/ActionItem";
import { Button, IconButton } from "./ui/Button";
import { ChevronDownIcon, CloseIcon, DownloadIcon, SearchIcon, SparklesIcon } from "./ui/icons";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuLabel,
  MenuSeparator,
  MenuTrigger,
  SubMenu,
} from "./ui/Menu";
import { NameDialog } from "./ui/NameDialog";
import { Tooltip } from "./ui/Tooltip";
import { WindowControls } from "./WindowControls";

/**
 * Barre du haut (refonte du 2026-11-19, docs/ux-refonte/direction.md § 3, audit du 2026-11-24) :
 * bibliothèque, menu « Projet », champ « Demander ou chercher » (⌘K), annuler avec les dernières
 * étapes, Exporter, compte. Sous macOS, les menus sont ceux de la barre native ; sous Windows,
 * le menu « … » les reprend depuis la MÊME description (`MENU_SPEC`). La barre sert de poignée
 * de fenêtre (`data-tauri-drag-region`).
 */
export function TopBar() {
  const { t } = useTranslation();
  useStore(actionsVersion);
  const [naming, setNaming] = useState(false);
  // Accueil ouvert : rien du projet (nom, bibliothèque, export) dans la barre.
  const home = useStore(homeStore);
  useLayoutActions(() => setNaming(true));

  return (
    <header
      data-tauri-drag-region
      className="relative grid h-(--spacing-topbar) shrink-0 grid-cols-[1fr_auto_1fr] items-center gap-4 bg-bg px-(--spacing-gutter) pt-[calc(var(--spacing-gutter)/2)] mac:pl-20 win:pr-[146px]"
    >
      <div data-tauri-drag-region className="flex min-w-0 items-center gap-2">
        {!home && <ProjectMenu />}
        {IS_WINDOWS && <AppMenu home={home} />}
      </div>

      <SearchField />

      <div data-tauri-drag-region className="flex min-w-0 items-center justify-end gap-2">
        <McpIndicator />
        {!home && <UndoControls />}
        {!home && <PluginTaskIndicator />}
        {!home && <ExportIndicator />}
        {!home && <ExportButton />}
        <AccountMenu />
      </div>
      {IS_WINDOWS && <WindowControls />}
      <NameDialog
        open={naming}
        title={t("layouts.saveTitle")}
        label={t("layouts.name")}
        onClose={() => setNaming(false)}
        warning={(name) => (name in layoutStore.get().named ? t("layouts.replace") : null)}
        onSubmit={(name) => saveNamedLayout(name)}
      />
    </header>
  );
}

/**
 * Menu « Projet », en grand (ambiance personnelle) : couverture, nom du fichier (point s'il
 * reste des modifications) et « Modifié il y a 2 min · 3 min 04 » ; dedans, enregistrer,
 * compositions et format, ouvrir, importer. La bibliothèque se replie par sa colonne (⌘1).
 */
function ProjectMenu() {
  const { t, i18n } = useTranslation();
  const status = useProjectStatus();
  const sequence = useSequence();
  const backupAt = useStore(lastBackupStore);
  const fileName = status?.file
    ? (status.file.split(/[\\/]/).pop() ?? status.file)
    : t("topbar.untitled");
  const format = sequence
    ? `${sizeLabel(sequence.width, sequence.height)} · ${t("composition.fpsShort", {
        fps: formatRate(sequence.fps, i18n.language),
      })}`
    : null;
  return (
    <Menu>
      <MenuTrigger asChild>
        <button
          type="button"
          aria-label={t("topbar.projectMenu", { name: fileName })}
          title={status?.file ?? undefined}
          className="flex min-w-0 items-center gap-3 rounded-lg py-1 pr-2.5 pl-1 text-left text-fg transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover data-[state=open]:bg-pressed"
        >
          <ProjectCover />
          <span className="flex min-w-0 flex-col">
            <span className="flex min-w-0 items-center gap-1.5">
              <span className="truncate text-md font-semibold tracking-[-0.01em]">{fileName}</span>
              {status?.dirty && (
                <span
                  className="h-1.5 w-1.5 shrink-0 rounded-full bg-fg-muted"
                  role="img"
                  aria-label={t("topbar.unsaved")}
                />
              )}
              <ChevronDownIcon size={14} className="shrink-0 text-fg-muted" aria-hidden />
            </span>
            <ProjectMeta />
          </span>
        </button>
      </MenuTrigger>
      <MenuContent>
        {status?.dirty && <MenuLabel>{t("topbar.unsaved")}</MenuLabel>}
        {status?.dirty && backupAt && (
          <MenuLabel>
            {t("topbar.backupAt", {
              time: new Intl.DateTimeFormat(i18n.language, { timeStyle: "short" }).format(backupAt),
            })}
          </MenuLabel>
        )}
        <ActionItem id="file.save" />
        <ActionItem id="file.saveAs" />
        <MenuSeparator />
        {format && (
          <MenuItem onSelect={() => compositionDialogStore.set(true)}>
            {t("topbar.format", { format })}
          </MenuItem>
        )}
        <SubMenu label={t("menu.compositions")}>
          <ActionItem id="composition.settings" />
          <ActionItem id="composition.new" />
          <ActionItem id="composition.duplicate" />
        </SubMenu>
        <MenuSeparator />
        <ActionItem id="file.import" />
        <ActionItem id="file.importFolder" />
        <ActionItem id="file.new" />
        <ActionItem id="file.open" />
        <ActionItem id="file.home" />
        <MenuSeparator />
        <ActionItem id="file.export" />
      </MenuContent>
    </Menu>
  );
}

/**
 * Champ « Demander ou chercher » : ouvre la palette (⌘K), qui propose d'abord les actions,
 * puis « Demander à Bobine ».
 */
function SearchField() {
  const { t } = useTranslation();
  const combo = useStore(bindingsStore)["view.palette"]?.[0];
  return (
    <Tooltip label={t("topbar.paletteTip")} actionId="view.palette">
      <button
        type="button"
        onClick={() => paletteOpen.set(true)}
        className="flex h-10 w-[min(26rem,36vw)] items-center gap-2.5 rounded-lg bg-field pr-1.5 pl-3.5 text-sm text-fg-subtle shadow-[var(--shadow-inset)] transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-field-hover hover:text-fg-muted"
      >
        <SearchIcon size={16} aria-hidden />
        <span className="flex-1 truncate text-left">{t("topbar.palette")}</span>
        {combo && <kbd className="kbd">{formatCombo(combo)}</kbd>}
      </button>
    </Tooltip>
  );
}

/**
 * Serveur MCP actif (knowledge/06) : icône IA au dégradé quand un client est connecté
 * (un seul à la fois au POC), grisée quand le serveur attend. Rien quand il est désactivé.
 */
function McpIndicator() {
  const { t } = useTranslation();
  const mcp = useStore(mcpStatusStore);
  if (!mcp.running) return null;
  // Pas de jargon (R-11) : « Connecté à Claude » en infobulle, l'icône seule dans la barre.
  const label = mcp.client
    ? `${t("topbar.mcpClaude")} (${mcp.client})`
    : t("aiSettings.mcpWaiting", { url: mcp.url ?? "" });
  return (
    <Tooltip label={label}>
      <button
        type="button"
        aria-label={label}
        onClick={() => aiSettingsOpen.set(true)}
        className="flex h-7 items-center rounded-md px-1.5 text-fg-muted hover:bg-hover"
      >
        <span
          className={`flex h-4 w-4 items-center justify-center rounded-sm transition-colors duration-(--dur-base) ease-(--ease-out) ${
            mcp.client ? "ai-gradient text-white" : "border border-border-strong"
          }`}
        >
          <SparklesIcon size={10} aria-hidden />
        </span>
      </button>
    </Tooltip>
  );
}

/**
 * Indicateur compact des exports en arrière-plan : tâche en cours (%), nombre en attente. Un clic
 * ouvre l'écran d'export, où la file se gère ; le montage reste libre pendant ce temps.
 */
function ExportIndicator() {
  const { t } = useTranslation();
  const { running, progress, waiting } = queueSummary(useStore(exportQueueStore));
  if (!running && waiting === 0) return null;
  const percent = Math.round(progress * 100);
  return (
    <div className="flex h-10 items-center gap-1 field pr-1 pl-1">
      <button
        type="button"
        aria-label={t("export.queue.open")}
        onClick={() => switchWorkspace("export")}
        className="flex h-8 items-center gap-2 rounded-md px-2"
      >
        <span className="tabular text-2xs text-fg-muted">
          {running?.status.state === "measuring"
            ? t("export.measuring")
            : t("export.queue.indicator", { percent })}
          {waiting > 0 && ` · ${t("export.queue.indicatorWaiting", { count: waiting })}`}
        </span>
        <span
          role="progressbar"
          aria-label={t("topbar.export")}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={percent}
          className="h-1 w-16 overflow-hidden rounded-full bg-track"
        >
          <span
            className="block h-full origin-left bg-accent transition-transform duration-(--dur-fast) ease-(--ease-out)"
            style={{ transform: `scaleX(${progress})` }}
          />
        </span>
      </button>
      {running && (
        <IconButton
          size="sm"
          icon={CloseIcon}
          label={t("export.cancel")}
          onClick={() => cancelExportTask(running.id)}
        />
      )}
    </div>
  );
}

/**
 * Calcul natif d'un plugin en cours (lot P4) : nom du plugin, avancement. Même allure que
 * l'indicateur d'export ; le montage reste libre pendant ce temps.
 */
function PluginTaskIndicator() {
  const { t } = useTranslation();
  const tasks = useStore(pluginTasksStore);
  const task = tasks[0];
  if (!task) return null;
  const percent = Math.round(task.progress * 100);
  const label = t("extensions.task.label", { plugin: task.plugin });
  return (
    <div className="flex h-10 items-center gap-2 field px-3" title={label}>
      <span className="tabular text-2xs text-fg-muted">
        {t("extensions.task.progress", { plugin: task.plugin, percent })}
        {tasks.length > 1 && ` · +${tasks.length - 1}`}
      </span>
      <span
        role="progressbar"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
        className="h-1 w-16 overflow-hidden rounded-full bg-track"
      >
        <span
          className="block h-full origin-left bg-accent transition-transform duration-(--dur-fast) ease-(--ease-out)"
          style={{ transform: `scaleX(${task.progress})` }}
        />
      </span>
    </div>
  );
}

/** Bouton principal (rouge) : ouvre l'écran d'export. */
function ExportButton() {
  const { t } = useTranslation();
  const { active } = useLayout();
  // Une seule action principale par écran (V0) : dans l'espace Export, c'est celle du panneau ;
  // le bouton reste là, en « Retour au montage » (audit du 2026-11-24, R-10).
  if (active === "export") {
    return (
      <Button size="lg" onClick={switchBack}>
        {t("topbar.backToEditing")}
      </Button>
    );
  }
  return (
    <Button
      variant="primary"
      icon={DownloadIcon}
      data-tour="export-button"
      size="lg"
      onClick={() => switchWorkspace("export")}
    >
      {t("topbar.export")}
    </Button>
  );
}
