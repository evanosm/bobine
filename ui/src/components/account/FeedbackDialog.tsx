import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type FeedbackCategory, type FeedbackContext } from "../../bindings";
import { reportIpcError } from "../../lib/ipc";
import { notify } from "../../lib/notifications";
import { createStore, useStore } from "../../lib/store";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Segmented } from "../ui/Segmented";

export const feedbackDialogOpen = createStore(false);

const CATEGORIES: FeedbackCategory[] = ["bug", "idea", "question", "other"];

/**
 * « Envoyer un retour… » (V8, knowledge/13 §9 bis) : catégorie, texte, e-mail si pas de compte,
 * journaux en option (décochés), et le contexte technique montré avant l'envoi. Rust envoie à
 * l'API Bobine ou, à défaut, ouvre le formulaire de V10 dans le navigateur.
 */
export function FeedbackDialog() {
  const { t } = useTranslation();
  const open = useStore(feedbackDialogOpen);
  const [context, setContext] = useState<FeedbackContext | null>(null);
  const [category, setCategory] = useState<FeedbackCategory>("bug");
  const [message, setMessage] = useState("");
  const [email, setEmail] = useState("");
  const [logs, setLogs] = useState(false);
  const [busy, setBusy] = useState(false);
  const close = () => feedbackDialogOpen.set(false);

  useEffect(() => {
    if (!open) return;
    setLogs(false);
    void commands.feedbackContext().then(setContext).catch(reportIpcError);
  }, [open]);

  const send = async () => {
    setBusy(true);
    try {
      const outcome = await commands.submitFeedback({
        category,
        message,
        contact_email: context?.signed_in || !email.trim() ? null : email.trim(),
        attach_logs: logs,
      });
      notify("ok", t(outcome === "sent" ? "feedback.sent" : "feedback.opened"));
      setMessage("");
      close();
    } catch (error) {
      notify(
        "error",
        String(error) === "no_feedback_target" ? t("feedback.noTarget") : t("feedback.failed"),
      );
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onClose={close}
      title={t("feedback.title")}
      actions={
        <>
          <Button variant="ghost" onClick={close}>
            {t("dialogs.cancel")}
          </Button>
          <Button variant="primary" disabled={busy || !message.trim()} onClick={() => void send()}>
            {t("feedback.send")}
          </Button>
        </>
      }
    >
      <Segmented
        label={t("feedback.category")}
        value={category}
        onChange={setCategory}
        options={CATEGORIES.map((value) => ({ value, label: t(`feedback.categories.${value}`) }))}
      />
      <label className="flex flex-col gap-1 text-sm text-fg-muted">
        {t("feedback.message")}
        <textarea
          autoFocus
          value={message}
          maxLength={10000}
          rows={5}
          placeholder={t("feedback.description")}
          onChange={(e) => setMessage(e.target.value)}
          className="field resize-none px-2 py-1.5 text-sm text-fg outline-none placeholder:text-fg-subtle"
        />
      </label>
      {context && !context.signed_in && (
        <label className="flex flex-col gap-1 text-sm text-fg-muted">
          {t("feedback.email")}
          <input
            type="email"
            autoComplete="email"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            className="h-7 field px-2 text-sm text-fg outline-none"
          />
        </label>
      )}
      <label className="flex items-center gap-2 text-sm text-fg-muted">
        <input
          type="checkbox"
          className="accent-accent"
          checked={logs}
          onChange={(e) => setLogs(e.target.checked)}
        />
        {t("feedback.attachLogs")}
      </label>
      {context && (
        <section className="flex flex-col gap-1 border-t border-border pt-3">
          <h3 className="text-2xs font-semibold text-fg-muted">{t("feedback.contextTitle")}</h3>
          <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-0.5 text-2xs">
            <dt className="text-fg-muted">{t("feedback.context.version")}</dt>
            <dd className="selectable text-fg">{context.app_version}</dd>
            <dt className="text-fg-muted">{t("feedback.context.system")}</dt>
            <dd className="selectable text-fg">
              {context.os} · {context.arch}
            </dd>
            <dt className="text-fg-muted">{t("feedback.context.plan")}</dt>
            <dd className="text-fg">{t(`account.plans.${context.plan}`)}</dd>
            <dt className="text-fg-muted">{t("feedback.context.installId")}</dt>
            <dd className="selectable truncate text-fg">{context.install_id}</dd>
          </dl>
          {!context.via_api && (
            <p className="text-2xs text-fg-muted">{t("feedback.browserFallback")}</p>
          )}
        </section>
      )}
    </Dialog>
  );
}
