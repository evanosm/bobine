import { useTranslation } from "react-i18next";
import { IS_MAC } from "../../actions/shortcuts";
import { commands, type ExportTask } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { useStore } from "../../lib/store";
import { Button, IconButton } from "../ui/Button";
import { AlertIcon, CheckIcon, CloseIcon } from "../ui/icons";
import {
  cancelExportTask,
  exportQueueStore,
  isExporting,
  isShareable,
  removeExportTask,
  revealExported,
  shareExportLater,
} from "./exportStore";

/** Ce que dit la ligne d'une tâche, à droite de son nom. */
function TaskState({ task }: { task: ExportTask }) {
  const { t } = useTranslation();
  const status = task.status;
  if (isExporting(status)) {
    return (
      <span className="tabular text-2xs text-fg-muted">
        {status.state === "measuring"
          ? t("export.measuring")
          : t(status.state === "preparing" ? "export.preparing" : "export.progress", {
              percent: Math.round((status.progress ?? 0) * 100),
            })}
      </span>
    );
  }
  switch (status.state) {
    case "waiting":
      return <span className="text-2xs text-fg-muted">{t("export.queue.waiting")}</span>;
    case "cancelled":
      return <span className="text-2xs text-fg-muted">{t("export.queue.cancelled")}</span>;
    case "failed":
      return (
        <span className="min-w-0 truncate text-2xs text-danger-fg" title={status.message}>
          {status.message}
        </span>
      );
    case "done":
      return (
        <>
          <Button variant="ghost" onClick={() => revealExported(status.path)}>
            {t(IS_MAC ? "export.revealMac" : "export.reveal")}
          </Button>
          {isShareable(status.path) && (
            <Button variant="ghost" onClick={() => void shareExportLater(status.path)}>
              {t("share.share")}
            </Button>
          )}
        </>
      );
    default:
      return null;
  }
}

function TaskIcon({ task }: { task: ExportTask }) {
  const state = task.status.state;
  if (isExporting(task.status)) return <span aria-hidden className="live-dot shrink-0" />;
  if (state === "done") return <CheckIcon size={14} aria-hidden className="shrink-0 text-accent" />;
  if (state === "failed") {
    return <AlertIcon size={14} aria-hidden className="shrink-0 text-danger-fg" />;
  }
  return <span aria-hidden className="h-1.5 w-1.5 shrink-0 rounded-full bg-fg-subtle" />;
}

/**
 * File d'export : la tâche en cours, celles en attente (retirables), puis les terminées (afficher
 * le fichier, lire la raison d'un échec). Les exports passent un par un, dans l'ordre.
 */
export function ExportQueue() {
  const { t } = useTranslation();
  const tasks = useStore(exportQueueStore);
  if (tasks.length === 0) return null;
  const hasFinished = tasks.some((task) =>
    ["done", "failed", "cancelled"].includes(task.status.state),
  );
  return (
    <section aria-label={t("export.queue.title")} className="border-t border-border px-2 py-2">
      <div className="flex items-center justify-between px-1 pb-1">
        <p className="text-2xs font-semibold text-fg-muted">{t("export.queue.title")}</p>
        {hasFinished && (
          <Button
            variant="ghost"
            onClick={() => void commands.clearFinishedExports().catch(reportIpcError)}
          >
            {t("export.queue.clear")}
          </Button>
        )}
      </div>
      <ul className="flex flex-col gap-0.5">
        {tasks.map((task) => {
          const running = isExporting(task.status);
          return (
            <li key={task.id} className="flex min-h-7 items-center gap-2 px-1 text-sm text-fg">
              <TaskIcon task={task} />
              <span className="min-w-0 flex-1 truncate" title={task.path}>
                {task.label}
              </span>
              <TaskState task={task} />
              <IconButton
                size="sm"
                icon={CloseIcon}
                label={t(running ? "export.cancel" : "export.queue.remove")}
                onClick={() => (running ? cancelExportTask(task.id) : removeExportTask(task.id))}
              />
            </li>
          );
        })}
      </ul>
    </section>
  );
}
