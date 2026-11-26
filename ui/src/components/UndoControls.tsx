import { useState } from "react";
import { useTranslation } from "react-i18next";
import { runAction } from "../actions/registry";
import { commands, type HistoryEntry_Serialize } from "../bindings";
import { openPanel } from "../layout/store";
import { reportIpcError } from "../lib/ipc";
import { useProjectStatus } from "../project/useProject";
import { ActionItem } from "./ui/ActionItem";
import { IconButton } from "./ui/Button";
import { ChevronDownIcon, UndoIcon } from "./ui/icons";
import { Menu, MenuContent, MenuItem, MenuLabel, MenuSeparator, MenuTrigger } from "./ui/Menu";
import { Tooltip } from "./ui/Tooltip";

/** Nombre d'étapes montrées dans la liste courte (le reste : panneau Historique). */
const RECENT = 10;

/**
 * Annuler, et la liste des dernières étapes (R-7, audit du 2026-11-24) : l'historique multi-étapes
 * est un atout de Bobine, il ne doit pas se cacher dans un tiroir. Le bouton annule d'un cran ;
 * la flèche ouvre les 10 dernières étapes (un clic y revient), « Rétablir » et l'Historique complet.
 */
export function UndoControls() {
  const { t } = useTranslation();
  const status = useProjectStatus();
  const [entries, setEntries] = useState<HistoryEntry_Serialize[]>([]);

  const load = (open: boolean) => {
    if (open) void commands.getHistory().then(setEntries).catch(reportIpcError);
  };
  const upToNow = entries.slice(0, entries.findIndex((e) => e.current) + 1).reverse();
  const recent = upToNow.slice(0, RECENT);

  return (
    <div className="flex items-center">
      <IconButton
        icon={UndoIcon}
        label={t("topbar.undo")}
        actionId="edit.undo"
        disabled={!status?.can_undo}
        onClick={() => runAction("edit.undo")}
      />
      <Menu onOpenChange={load}>
        <Tooltip label={t("topbar.steps")}>
          <MenuTrigger asChild>
            <button
              type="button"
              aria-label={t("topbar.steps")}
              className="flex h-7 w-5 items-center justify-center rounded-md text-fg-muted hover:bg-hover hover:text-fg data-[state=open]:bg-pressed data-[state=open]:text-fg"
            >
              <ChevronDownIcon size={12} aria-hidden />
            </button>
          </MenuTrigger>
        </Tooltip>
        <MenuContent align="end" className="w-64">
          <MenuLabel>{t("topbar.steps")}</MenuLabel>
          {recent.length === 0 && (
            <MenuItem disabled onSelect={() => {}}>
              {t("topbar.stepsEmpty")}
            </MenuItem>
          )}
          {recent.map((entry) => (
            <MenuItem
              key={entry.snapshot}
              checked={entry.current}
              onSelect={() => void commands.goToHistory(entry.snapshot).catch(reportIpcError)}
            >
              <span className="block max-w-48 truncate">{entry.label ?? t("history.initial")}</span>
            </MenuItem>
          ))}
          <MenuSeparator />
          <ActionItem id="edit.redo" />
          <MenuItem onSelect={() => openPanel("history")}>{t("topbar.allHistory")}</MenuItem>
        </MenuContent>
      </Menu>
    </div>
  );
}
