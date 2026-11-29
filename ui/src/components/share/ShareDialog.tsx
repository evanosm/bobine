import { type ReactNode, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ShareError_Serialize as ShareError } from "../../bindings";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { accountStore, openAccount, openConsentPage, openPricing } from "../account/account";
import { formatBytes } from "../export/exportStore";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import {
  AlertIcon,
  CheckIcon,
  ClockIcon,
  CopyIcon,
  ExternalIcon,
  EyeIcon,
  type Icon,
  LockIcon,
} from "../ui/icons";
import { Tooltip } from "../ui/Tooltip";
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
  shareStatus,
  startUpload,
  type UploadState,
  uploadsStore,
} from "./share";

/** Durée du « Copié » dans le bouton, au lieu d'une notification (§8). */
const COPIED_MS = 2_000;

/**
 * Fenêtre « Partager » (docs/compte/partage.md §8) : l'envoi part en tâche de fond et le lien est
 * créé dès son ouverture, copiable pendant que le fichier part. Une ligne dit où en est la version
 * web (envoi, préparation, prête à regarder) ; trois pastilles résument les réglages du lien et
 * ouvrent le tableau de bord du site sur ce fichier, seul endroit où ils se changent. Sans compte
 * ou au Gratuit, elle dit quoi faire ; ouverte avant un rendu (`before`), elle dit seulement le refus.
 */
export function ShareDialog() {
  const { t } = useTranslation();
  const dialog = useStore(shareDialogStore);
  const account = useStore(accountStore);
  const uploads = useStore(uploadsStore);
  const gate = shareGate(account);

  const path = dialog?.path ?? null;
  const needsStart =
    !!dialog &&
    !dialog.before &&
    gate === "ok" &&
    !dialog.task &&
    !dialog.starting &&
    !dialog.error;
  useEffect(() => {
    if (needsStart && path) void startUpload(path);
  }, [needsStart, path]);

  if (!dialog) return null;
  const close = () => shareDialogStore.set(null);
  const upload = dialog.task ? (uploads[dialog.task] ?? null) : null;
  const name = upload?.name ?? fileName(dialog.path);
  const title = dialog.before ? t("share.dialog.titleBefore") : t("share.dialog.title", { name });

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
  if (dialog.before || failure) {
    return (
      <Dialog
        onClose={close}
        title={title}
        width="sm"
        actions={
          <Button variant="ghost" onClick={close}>
            {t("dialogs.close")}
          </Button>
        }
      >
        {failure && (
          <Failure
            failure={failure}
            retry={dialog.before ? null : () => void startUpload(dialog.path)}
          />
        )}
      </Dialog>
    );
  }

  const fileId = upload?.fileId ?? null;
  const sending = upload?.state === "uploading" || upload?.state === "paused";
  return (
    <Dialog
      onClose={close}
      title={title}
      focusFirst={false}
      actions={
        <>
          {fileId && (
            <Button variant="ghost" icon={ExternalIcon} onClick={() => openCloudSite(fileId)}>
              {t("share.manage")}
            </Button>
          )}
          <Tooltip label={sending ? t("share.upload.hint") : t("dialogs.close")}>
            <Button onClick={close}>{t("dialogs.close")}</Button>
          </Tooltip>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <LinkRow upload={upload} />
        <SettingChips fileId={upload?.fileId ?? null} />
        <StatusLine upload={upload} />
      </div>
    </Dialog>
  );
}

/** Le lien, copiable dès qu'il existe (pendant l'envoi). Même hauteur avant et après. */
function LinkRow({ upload }: { upload: UploadState | null }) {
  const { t } = useTranslation();
  if (upload?.linkError) {
    return <Failure failure={upload.linkError} retry={() => void createLink(upload.task)} />;
  }
  const link = upload?.link ?? null;
  return (
    <div className="flex items-center gap-2">
      <code
        className={`selectable min-w-0 flex-1 truncate field px-2.5 py-2 text-sm transition-opacity duration-(--dur-fast) ease-(--ease-out) ${
          link ? "text-fg" : "font-sans text-fg-muted opacity-70"
        }`}
      >
        {link
          ? link.url
          : upload?.state === "preparing"
            ? t("share.upload.linkAfter")
            : t("share.upload.linking")}
      </code>
      <CopyButton url={link?.url ?? null} />
    </div>
  );
}

/**
 * « Copier le lien » qui devient « Copié » 2 s (pas de notification, pas de copie d'office). Les
 * deux libellés sont posés l'un sur l'autre : le bouton garde sa largeur, seule l'opacité change.
 */
function CopyButton({ url }: { url: string | null }) {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), COPIED_MS);
    return () => clearTimeout(timer);
  }, [copied]);
  const face = (shown: boolean, icon: Icon, label: string): ReactNode => {
    const Glyph = icon;
    return (
      <span
        aria-hidden={!shown}
        className={`col-start-1 row-start-1 flex items-center justify-center gap-1.5 transition-[opacity,transform] duration-(--dur-fast) ease-(--ease-out) ${
          shown ? "scale-100 opacity-100" : "scale-[0.9] opacity-0"
        }`}
      >
        <Glyph size={16} aria-hidden />
        {label}
      </span>
    );
  };
  return (
    <Button
      variant="primary"
      disabled={!url}
      // Action principale : le focus y va dès que le lien est là.
      autoFocus={!!url}
      aria-label={copied ? t("share.copied") : t("share.copy")}
      onClick={() => {
        if (url) void copyLink(url).then((ok) => ok && setCopied(true));
      }}
    >
      <span className="grid">
        {face(!copied, CopyIcon, t("share.copy"))}
        {face(copied, CheckIcon, t("share.copied"))}
      </span>
    </Button>
  );
}

/** Où en est le partage : envoi (pourcentage), préparation de la version web, prête à regarder. */
function StatusLine({ upload }: { upload: UploadState | null }) {
  const { t, i18n } = useTranslation();
  const status = upload ? shareStatus(upload) : null;
  const sending =
    !status ||
    status.kind === "converting" ||
    status.kind === "uploading" ||
    status.kind === "paused";
  const progress = upload?.progress ?? 0;
  const percent = status && "percent" in status ? status.percent : 0;
  const label = !status
    ? t("share.upload.starting")
    : status.kind === "converting"
      ? t("share.upload.converting", { percent })
      : status.kind === "uploading"
        ? t("share.upload.progress", { percent })
        : status.kind === "paused"
          ? t("share.upload.paused")
          : tk(`share.web.${status.kind}`);
  const detail =
    upload && sending && upload.state !== "preparing"
      ? [
          t("share.upload.bytes", {
            sent: formatBytes(upload.bytes * progress, i18n.language),
            total: formatBytes(upload.bytes, i18n.language),
          }),
          upload.state === "uploading" && upload.etaS
            ? t("share.upload.eta", { minutes: Math.max(1, Math.round(upload.etaS / 60)) })
            : null,
        ]
          .filter(Boolean)
          .join(" · ")
      : null;
  return (
    <div className="flex flex-col gap-2" aria-live="polite">
      <div className="flex min-h-7 items-center gap-2 text-sm">
        {status?.kind === "ready" && <CheckIcon size={16} className="text-accent" aria-hidden />}
        {status?.kind === "failed" && (
          <AlertIcon size={16} className="text-danger-fg" aria-hidden />
        )}
        <span className={`tabular ${status?.kind === "ready" ? "text-fg" : "text-fg-muted"}`}>
          {label}
        </span>
        <span className="ml-auto flex min-w-0 items-center gap-1">
          {detail && <span className="tabular truncate text-2xs text-fg-muted">{detail}</span>}
          {upload?.state === "paused" && (
            <Button variant="ghost" onClick={() => resumeUpload(upload.task)}>
              {t("share.resume")}
            </Button>
          )}
          {upload && sending && (
            <Button variant="ghost" onClick={() => cancelUpload(upload.task)}>
              {t("share.upload.stop")}
            </Button>
          )}
        </span>
      </div>
      {/* La barre reste en place une fois l'envoi fini : elle s'efface, rien ne saute. */}
      <span
        role="progressbar"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={sending ? percent : 100}
        className={`h-1 overflow-hidden rounded-full bg-track transition-opacity duration-(--dur-base) ease-(--ease-out) ${
          sending ? "opacity-100" : "opacity-0"
        }`}
      >
        <span
          className="block h-full origin-left bg-accent transition-transform duration-(--dur-fast) ease-(--ease-out)"
          style={{ transform: `scaleX(${sending ? progress : 1})` }}
        />
      </span>
    </div>
  );
}

/** Réglages du lien en trois pastilles ; un clic ouvre le tableau de bord sur ce fichier. */
function SettingChips({ fileId }: { fileId: string | null }) {
  const { t } = useTranslation();
  const chips: { icon: Icon; label: string; hint: string }[] = [
    {
      icon: ClockIcon,
      label: t("share.chips.days", { days: LINK_DAYS }),
      hint: t("share.chips.daysHint"),
    },
    { icon: LockIcon, label: t("share.chips.open"), hint: t("share.chips.openHint") },
    { icon: EyeIcon, label: t("share.chips.watermark"), hint: t("share.chips.watermarkHint") },
  ];
  return (
    <ul className="flex flex-wrap gap-1.5">
      {chips.map(({ icon: Glyph, label, hint }) => (
        <li key={label}>
          <Tooltip label={hint}>
            <button
              type="button"
              // Avant l'ouverture de l'envoi, pas encore de fichier à régler : posée, pas cliquable.
              disabled={!fileId}
              onClick={() => fileId && openCloudSite(fileId)}
              className="press flex h-7 items-center gap-1.5 rounded-full bg-hover px-2.5 text-2xs text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-pressed hover:text-fg disabled:pointer-events-none"
            >
              <Glyph size={14} aria-hidden />
              {label}
            </button>
          </Tooltip>
        </li>
      ))}
    </ul>
  );
}

/** Un refus et quoi faire : se connecter, changer d'offre, faire de la place, réessayer. */
function Failure({ failure, retry }: { failure: ShareError; retry: (() => void) | null }) {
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
        {failure.code === "consent_required" && (
          <Button icon={ExternalIcon} onClick={openConsentPage}>
            {t("share.consent")}
          </Button>
        )}
        {plan && <Button onClick={() => void openPricing("share")}>{t("account.seePlans")}</Button>}
        {full && (
          <Button icon={ExternalIcon} onClick={() => openCloudSite()}>
            {t("share.manage")}
          </Button>
        )}
        {retry && !plan && !full && failure.code !== "signed_out" && (
          <Button onClick={retry}>{t("share.retry")}</Button>
        )}
      </div>
    </div>
  );
}
