import { getVersion } from "@tauri-apps/api/app";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { noticeLogStore } from "../../lib/notifications";
import { useStore } from "../../lib/store";
import { recentsStore } from "../home/recents";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { AlertIcon, CheckCircleIcon, InfoIcon } from "../ui/icons";
import { helpDialogStore } from "./helpStore";

/** Fenêtres du menu Aide : « Nouveautés » et le journal des derniers messages (R-12, R-15). */
export function HelpDialogs() {
  const which = useStore(helpDialogStore);
  const close = () => helpDialogStore.set(null);
  return (
    <>
      <WhatsNewDialog open={which === "whatsNew"} onClose={close} />
      <NoticeLogDialog open={which === "notices"} onClose={close} />
    </>
  );
}

function WhatsNewDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { t } = useTranslation();
  const { whatsNew } = useStore(recentsStore);
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    if (!open) return;
    void getVersion()
      .then(setVersion)
      .catch(() => setVersion(null));
  }, [open]);
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={t("help.whatsNew.title", { version: version ?? "" })}
      actions={
        <Button variant="primary" onClick={onClose}>
          {t("dialogs.close")}
        </Button>
      }
    >
      <p className="selectable whitespace-pre-line text-sm text-fg-muted">
        {whatsNew?.notes ?? t("help.whatsNew.empty")}
      </p>
    </Dialog>
  );
}

function NoticeLogDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const log = useStore(noticeLogStore);
  const time = new Intl.DateTimeFormat(i18n.language, { timeStyle: "medium" });
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={t("help.notices.title")}
      description={t("help.notices.hint")}
      actions={
        <Button variant="primary" onClick={onClose}>
          {t("dialogs.close")}
        </Button>
      }
    >
      {log.length === 0 ? (
        <p className="text-sm text-fg-muted">{t("help.notices.empty")}</p>
      ) : (
        <ol className="flex max-h-80 flex-col gap-1.5 overflow-y-auto">
          {log.map((entry) => {
            const Icon =
              entry.kind === "error" ? AlertIcon : entry.kind === "ok" ? CheckCircleIcon : InfoIcon;
            const color =
              entry.kind === "error"
                ? "text-danger"
                : entry.kind === "ok"
                  ? "text-ok"
                  : "text-info";
            return (
              <li key={entry.id} className="flex items-start gap-2 text-sm">
                <Icon size={16} className={`mt-0.5 shrink-0 ${color}`} aria-hidden />
                <span className="selectable min-w-0 flex-1 text-fg">{entry.text}</span>
                <time className="shrink-0 text-2xs text-fg-subtle tabular">
                  {time.format(entry.at)}
                </time>
              </li>
            );
          })}
        </ol>
      )}
    </Dialog>
  );
}
