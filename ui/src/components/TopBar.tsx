import { useState } from "react";
import { useTranslation } from "react-i18next";
import { actionsVersion, runAction } from "../actions/registry";
import { bindingsStore, formatCombo, IS_WINDOWS } from "../actions/shortcuts";
import { paletteOpen } from "../actions/useAppActions";
import { type PluginTaskKind, pluginTasksStore } from "../extensions/pluginTasks";
import { layoutStore, saveNamedLayout } from "../layout/store";
import { useStore } from "../lib/store";
import { lastBackupStore } from "../project/autosave";
import { formatRate, sizeLabel } from "../project/compositions";
import { homeStore } from "../project/files";
import { useProjectStatus, useSequence } from "../project/useProject";
import { AccountMenu } from "./account/AccountMenu";
import { aiSettingsOpen, mcpStatusStore } from "./ai/agent";
import { compositionDialogStore } from "./composition/CompositionDialog";
import { exportSessionStore } from "./export/exportSession";
import { ProjectCover, ProjectMeta } from "./ProjectIdentity";
import { AppMenu, useLayoutActions } from "./TopBarMenu";
import { UndoControls } from "./UndoControls";
import { ActionItem } from "./ui/ActionItem";
import { Button } from "./ui/Button";
import { BobIcon, ChevronDownIcon, CloseIcon, DownloadIcon, SearchIcon } from "./ui/icons";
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
      className="relative grid h-(--spacing-topbar) shrink-0 grid-cols-[1fr_auto] items-center gap-4 bg-bg px-3 mac:pl-20 win:pr-[146px]"
    >
      <div data-tauri-drag-region className="flex min-w-0 items-center gap-2">
        {!home && <ProjectMenu />}
        {IS_WINDOWS && <AppMenu home={home} />}
      </div>

      <div data-tauri-drag-region className="flex min-w-0 items-center justify-end gap-2">
        <SearchButton />
        <McpIndicator />
        {!home && <UndoControls />}
        {!home && <PluginTaskIndicator />}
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
          className="flex min-w-0 items-center gap-3 rounded-lg py-1 pr-2.5 pl-1 text-left text-fg transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover data-[state=open]:bg-pressed"
        >
          <ProjectCover />
          {/* Scène : le nom seul sur la ligne, la date et la durée passent dans le menu (plus de
            légende grise sous le titre). */}
          <span className="flex min-w-0 items-center gap-1.5">
            <span className="truncate text-base font-semibold tracking-[-0.01em]">{fileName}</span>
            {status?.dirty && (
              <span
                className="h-1.5 w-1.5 shrink-0 rounded-full bg-fg-muted"
                role="img"
                aria-label={t("topbar.unsaved")}
              />
            )}
            <ChevronDownIcon size={14} className="shrink-0 text-fg-muted" aria-hidden />
          </span>
        </button>
      </MenuTrigger>
      <MenuContent>
        <MenuLabel>
          <ProjectMeta />
        </MenuLabel>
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
        <ActionItem id="file.share" />
      </MenuContent>
    </Menu>
  );
}

/**
 * Recherche (⌘K) : un bouton rond à droite (Scène, 2026-11-27). Bob a sa propre pilule sous
 * l'image ; la palette reste l'accélérateur des actions.
 */
function SearchButton() {
  const { t } = useTranslation();
  const combo = useStore(bindingsStore)["view.palette"]?.[0];
  const label = combo
    ? `${t("topbar.paletteTip")} (${formatCombo(combo)})`
    : t("topbar.paletteTip");
  return (
    <Tooltip label={t("topbar.paletteTip")} actionId="view.palette">
      <button
        type="button"
        aria-label={label}
        onClick={() => paletteOpen.set(true)}
        className="press flex h-8 w-8 items-center justify-center rounded-full bg-field text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-field-hover hover:text-fg"
      >
        <SearchIcon size={16} aria-hidden />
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
          <BobIcon size={10} aria-hidden />
        </span>
      </button>
    </Tooltip>
  );
}

/** Textes de la tâche de fond selon sa sorte. */
const TASK_KEYS = {
  native: {
    label: "extensions.task.label",
    progress: "extensions.task.progress",
    cancel: "extensions.task.cancel",
  },
  resources: {
    label: "extensions.task.downloadLabel",
    progress: "extensions.task.download",
    cancel: "extensions.task.cancel",
  },
  cloud: {
    label: "extensions.task.cloudLabel",
    progress: "extensions.task.cloud",
    cancel: "extensions.task.cancelCloud",
  },
  share: {
    label: "share.task.label",
    progress: "share.task.progress",
    cancel: "share.task.cancel",
  },
} as const satisfies Record<PluginTaskKind, { label: string; progress: string; cancel: string }>;

/**
 * Calcul natif d'un plugin en cours (lot P4), téléchargement de ses ressources (0.6.6-R) ou rendu
 * cloud : nom du plugin, avancement, Annuler pour un téléchargement ou un rendu cloud. Le montage
 * reste libre pendant ce temps.
 */
function PluginTaskIndicator() {
  const { t } = useTranslation();
  const tasks = useStore(pluginTasksStore);
  const task = tasks[0];
  if (!task) return null;
  const percent = Math.round(task.progress * 100);
  const keys = TASK_KEYS[task.kind];
  const label = t(keys.label, { plugin: task.plugin });
  const cancelLabel = t(keys.cancel);
  return (
    <div className="flex h-10 items-center gap-2 field px-3" title={label}>
      <span className="tabular text-2xs text-fg-muted">
        {t(keys.progress, { plugin: task.plugin, percent })}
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
      {task.cancel && (
        <button
          type="button"
          aria-label={cancelLabel}
          title={cancelLabel}
          onClick={task.cancel}
          className="press -mr-1 inline-flex h-6 w-6 items-center justify-center rounded-full text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover hover:text-fg"
        >
          <CloseIcon size={12} aria-hidden />
        </button>
      )}
    </div>
  );
}

/**
 * Bouton principal (rouge) : ouvre l'export sur la scène (colonne Export, cadres des formats sur
 * l'image). Une seule action principale par écran (V0) : colonne ouverte, c'est son « Exporter » ;
 * celui-ci passe en bouton enfoncé et la referme.
 */
function ExportButton() {
  const { t } = useTranslation();
  const open = useStore(exportSessionStore).open;
  return (
    <Button
      variant={open ? "secondary" : "primary"}
      icon={DownloadIcon}
      size="lg"
      aria-pressed={open}
      onClick={() => runAction("file.export")}
    >
      {t("topbar.export")}
    </Button>
  );
}
