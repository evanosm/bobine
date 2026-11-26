import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { exportStatusStore, isExporting } from "../export/exportStore";
import { Button, IconButton } from "../ui/Button";
import { DownloadIcon, MoreIcon, RefreshIcon } from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "../ui/Menu";
import { ignoreVersion, installUpdate, later, updateNoticeShown, updateStore } from "./updates";

/**
 * Notification de mise à jour (knowledge/07) : discrète, en bas à gauche (les messages
 * éphémères, centrés, passent alors à droite), avec la version, les notes et deux boutons (Plus tard, Installer) ; « Ignorer » est dans un menu.
 * Pendant le téléchargement, une barre de progression ; « Installer et redémarrer » attend la
 * fin du téléchargement et de l'export en cours.
 */
export function UpdateNotice() {
  const { t } = useTranslation();
  const update = useStore(updateStore);
  const exporting = isExporting(useStore(exportStatusStore));
  const [notesOpen, setNotesOpen] = useState(false);
  const [installing, setInstalling] = useState(false);
  const { state } = update;
  if (!updateNoticeShown(update) || (state.state !== "downloading" && state.state !== "ready"))
    return null;
  const ready = state.state === "ready";
  const progress = state.state === "downloading" ? state.progress : null;
  const percent = Math.round((progress ?? 0) * 100);

  return (
    <section
      aria-label={t("updates.title", { version: state.version })}
      className="film-ticket film-dark fixed bottom-3 left-3 z-50 flex w-80 flex-col gap-2 px-3 pt-5 pb-3 text-sm"
    >
      <span aria-hidden className="film-perf" />
      <div className="flex items-center gap-2">
        <DownloadIcon size={16} className="text-accent" aria-hidden />
        <span className="flex-1 font-medium text-fg">
          {t("updates.title", { version: state.version })}
        </span>
      </div>
      {state.notes && (
        <div className="text-2xs text-fg-muted">
          <button
            type="button"
            className="underline-offset-2 hover:text-fg hover:underline"
            onClick={() => setNotesOpen((v) => !v)}
          >
            {notesOpen ? t("updates.hideNotes") : t("updates.showNotes")}
          </button>
          {notesOpen && (
            <p className="mt-1 max-h-40 overflow-y-auto whitespace-pre-wrap">{state.notes}</p>
          )}
        </div>
      )}
      {!ready && (
        <div className="flex flex-col gap-1">
          <div
            role="progressbar"
            aria-label={t("updates.downloading")}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={progress == null ? undefined : percent}
            className="h-1 overflow-hidden rounded-full bg-track"
          >
            <div
              className="h-full origin-left bg-accent transition-transform duration-(--dur-fast) ease-(--ease-out)"
              style={{ transform: `scaleX(${percent / 100})` }}
            />
          </div>
          <span className="tabular text-2xs text-fg-muted">
            {progress == null
              ? t("updates.downloading")
              : t("updates.downloadingPercent", { percent: Math.round(progress * 100) })}
          </span>
        </div>
      )}
      {ready && exporting && (
        <p className="text-2xs text-fg-muted">{t("updates.errors.export_running")}</p>
      )}
      <div className="flex flex-wrap items-center justify-end gap-1">
        {/* « Ignorer cette version » est rare : rangé dans un menu, deux boutons restent. */}
        <Menu>
          <MenuTrigger asChild>
            <IconButton icon={MoreIcon} label={t("updates.more")} />
          </MenuTrigger>
          <MenuContent align="end">
            <MenuItem onSelect={() => void ignoreVersion(state.version)}>
              {t("updates.ignore")}
            </MenuItem>
          </MenuContent>
        </Menu>
        <Button variant="ghost" onClick={later}>
          {t("updates.later")}
        </Button>
        <Button
          variant="primary"
          icon={RefreshIcon}
          disabled={!ready || installing || exporting}
          onClick={() => {
            setInstalling(true);
            void installUpdate().finally(() => setInstalling(false));
          }}
        >
          {t("updates.install")}
        </Button>
      </div>
    </section>
  );
}
