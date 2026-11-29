import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { ShareError_Serialize as ShareError } from "../../bindings";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { accountStore, openAccount, openPricing } from "../account/account";
import { formatBytes } from "../export/exportStore";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { CopyIcon, ExternalIcon } from "../ui/icons";
import {
  cancelUpload,
  copyLink,
  createLink,
  fileName,
  LINK_DAYS,
  openCloudSite,
  resumeUpload,
  shareDialogStore,
  shareErrorText,
  shareGate,
  startUpload,
  type UploadState,
  uploadsStore,
} from "./share";

/**
 * Fenêtre « Partager » (docs/compte/partage.md, périmètre réduit le 2026-11-29 : la gestion vit
 * sur le site) : l'envoi part tout de suite en tâche de fond, puis un lien aux réglages proposés
 * est créé. La fenêtre donne le lien à copier et ouvre le tableau de bord du site pour le régler. Sans compte
 * ou au Gratuit, elle dit quoi faire.
 */
export function ShareDialog() {
  const { t } = useTranslation();
  const dialog = useStore(shareDialogStore);
  const account = useStore(accountStore);
  const uploads = useStore(uploadsStore);
  const gate = shareGate(account);

  const path = dialog?.path ?? null;
  const needsStart = !!dialog && gate === "ok" && !dialog.task && !dialog.starting && !dialog.error;
  useEffect(() => {
    if (needsStart && path) void startUpload(path);
  }, [needsStart, path]);

  if (!dialog) return null;
  const close = () => shareDialogStore.set(null);
  const upload = dialog.task ? (uploads[dialog.task] ?? null) : null;
  const name = upload?.name ?? fileName(dialog.path);
  const title = t("share.dialog.title", { name });

  if (gate !== "ok") {
    return (
      <Dialog
        onClose={close}
        title={title}
        width="sm"
        actions={
          gate === "unconfigured" ? (
            <Button variant="primary" onClick={close}>
              {t("dialogs.close")}
            </Button>
          ) : (
            <>
              <Button variant="ghost" onClick={close}>
                {t("dialogs.cancel")}
              </Button>
              <Button
                variant="primary"
                onClick={() => {
                  close();
                  if (gate === "signed_out") openAccount();
                  else void openPricing("share");
                }}
              >
                {gate === "signed_out" ? t("account.menu.signIn") : t("account.seePlans")}
              </Button>
            </>
          )
        }
      >
        <p className="text-sm text-fg-muted">{tk(`share.gate.${gate}`)}</p>
      </Dialog>
    );
  }

  const failure = dialog.error ?? (upload?.state === "failed" ? upload.error : null);
  const link = upload?.state === "ready" ? upload.link : null;
  const busy = !failure && !link;
  const fileId = upload?.fileId ?? null;
  return (
    <Dialog
      onClose={close}
      title={title}
      focusFirst={false}
      actions={
        link ? (
          <>
            <Button variant="ghost" icon={ExternalIcon} onClick={() => openCloudSite(fileId)}>
              {t("share.manage")}
            </Button>
            <Button
              variant="primary"
              icon={CopyIcon}
              // Action principale : le focus y va dès que le lien est là.
              autoFocus
              onClick={() => void copyLink(link.url)}
            >
              {t("share.copy")}
            </Button>
          </>
        ) : (
          <Button variant="ghost" onClick={close}>
            {t("dialogs.close")}
          </Button>
        )
      }
    >
      {failure && (
        <Failure
          failure={failure}
          retry={() => {
            // Fichier en ligne mais lien refusé : on ne renvoie que le lien.
            if (upload && upload.progress >= 1) void createLink(upload.task);
            else void startUpload(dialog.path);
          }}
        />
      )}
      {busy && <Progress upload={upload} />}
      {link && (
        <div className="flex flex-col gap-2">
          <code className="selectable truncate field px-2.5 py-2 text-sm text-fg">{link.url}</code>
          <p className="text-2xs text-fg-muted">{t("share.defaults", { days: LINK_DAYS })}</p>
        </div>
      )}
    </Dialog>
  );
}

/** Un refus et quoi faire : se connecter, changer d'offre, faire de la place, réessayer. */
function Failure({ failure, retry }: { failure: ShareError; retry: () => void }) {
  const { t, i18n } = useTranslation();
  const plan = failure.code === "plan" || failure.code === "too_large";
  const full = failure.code === "quota" || failure.code === "links_limit";
  return (
    <div role="alert" className="flex flex-col gap-3 rounded-lg bg-hover px-3 py-2.5 text-sm">
      <p className="text-fg">{shareErrorText(failure, i18n.language)}</p>
      <div className="flex flex-wrap gap-2">
        {failure.code === "signed_out" && (
          <Button onClick={openAccount}>{t("account.menu.signIn")}</Button>
        )}
        {plan && <Button onClick={() => void openPricing("share")}>{t("account.seePlans")}</Button>}
        {full && (
          <Button icon={ExternalIcon} onClick={() => openCloudSite()}>
            {t("share.manage")}
          </Button>
        )}
        {!plan && !full && failure.code !== "signed_out" && (
          <Button onClick={retry}>{t("share.retry")}</Button>
        )}
      </div>
    </div>
  );
}

/** Envoi en cours, en pause ou lien en création. */
function Progress({ upload }: { upload: UploadState | null }) {
  const { t, i18n } = useTranslation();
  const progress = upload?.progress ?? 0;
  const percent = Math.round(progress * 100);
  const label = !upload
    ? t("share.upload.starting")
    : upload.state === "linking"
      ? t("share.upload.linking")
      : upload.state === "paused"
        ? t("share.upload.paused")
        : t("share.upload.progress", { percent });
  return (
    <div className="flex flex-col gap-2 rounded-lg bg-hover px-3 py-2.5">
      <div className="flex items-baseline justify-between gap-3 text-sm">
        <span className="tabular text-fg">{label}</span>
        {upload && (
          <span className="tabular text-2xs text-fg-muted">
            {formatBytes(upload.bytes, i18n.language)}
          </span>
        )}
      </div>
      <span
        role="progressbar"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
        className="h-1 overflow-hidden rounded-full bg-track"
      >
        <span
          className="block h-full origin-left bg-accent transition-transform duration-(--dur-fast) ease-(--ease-out)"
          style={{ transform: `scaleX(${progress})` }}
        />
      </span>
      {upload && (upload.state === "uploading" || upload.state === "paused") && (
        <div className="flex items-center justify-between gap-2">
          <span className="text-2xs text-fg-muted">{t("share.upload.hint")}</span>
          <span className="flex gap-1">
            {upload.state === "paused" && (
              <Button variant="ghost" onClick={() => resumeUpload(upload.task)}>
                {t("share.resume")}
              </Button>
            )}
            <Button variant="ghost" onClick={() => cancelUpload(upload.task)}>
              {t("share.upload.stop")}
            </Button>
          </span>
        </div>
      )}
    </div>
  );
}
