import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { Button } from "../ui/Button";
import { AlertIcon, CloseIcon } from "../ui/icons";
import { updateNoticeShown, updateStore } from "../updates/updates";
import { accountStore, openSitePage, pastDueDismissed, usageStore } from "./account";

/**
 * Bandeau persistant quand le paiement de l'abonnement a été refusé : discret, en bas à gauche
 * (au-dessus de la notification de mise à jour s'il y en a une), fermable pour la session.
 */
export function PastDueNotice() {
  const { t } = useTranslation();
  const usage = useStore(usageStore);
  const account = useStore(accountStore);
  const dismissed = useStore(pastDueDismissed);
  const update = useStore(updateStore);
  if (
    dismissed ||
    !account?.pricing_available ||
    usage.state !== "ready" ||
    usage.usage.subscription_status !== "past_due"
  )
    return null;

  return (
    <section
      aria-label={t("account.pastDue.title")}
      className={`fixed left-3 z-50 flex w-80 flex-col gap-2 rounded-lg bg-overlay/95 p-3 text-sm shadow-[var(--shadow-float)] backdrop-blur-xl backdrop-saturate-150 ${updateNoticeShown(update) ? "bottom-44" : "bottom-3"}`}
    >
      <div className="flex items-start gap-2">
        <AlertIcon size={16} className="mt-0.5 shrink-0 text-warning" aria-hidden />
        <p className="flex-1 text-fg">{t("account.pastDue.text")}</p>
        <button
          type="button"
          aria-label={t("account.pastDue.dismiss")}
          className="text-fg-muted hover:text-fg"
          onClick={() => pastDueDismissed.set(true)}
        >
          <CloseIcon size={14} aria-hidden />
        </button>
      </div>
      <div className="flex justify-end">
        <Button variant="primary" onClick={() => void openSitePage("account")}>
          {t("account.pastDue.action")}
        </Button>
      </div>
    </section>
  );
}
