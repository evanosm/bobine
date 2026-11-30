import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { AccountView_Serialize as AccountView } from "../../bindings";
import { tk } from "../../i18n";
import { notify } from "../../lib/notifications";
import { useStore } from "../../lib/store";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Toggle } from "../ui/Toggle";
import { Tooltip } from "../ui/Tooltip";
import {
  accountDialogOpen,
  accountStore,
  consentStore,
  firstNameOf,
  greetingOf,
  initialOf,
  loadAccount,
  loadReferral,
  loadUsage,
  openBuyCredits,
  openPricing,
  openSitePage,
  planOf,
  referralStore,
  saveFirstName,
  setConsent,
  signOut,
  usageStore,
} from "./account";
import { formatCredits, REFERRAL_CREDITS } from "./credits";
import { SignInFlow } from "./SignInFlow";
import { UsageView } from "./Usage";

/**
 * Fenêtre du compte (V8) : connexion quand on ne l'est pas, détail de l'offre et des compteurs
 * sinon, et le réglage de la mesure d'usage. Le résumé rapide vit dans la barre du haut
 * (`AccountMenu`) ; cette fenêtre en est le détail.
 */
export function AccountDialog() {
  const { t } = useTranslation();
  const open = useStore(accountDialogOpen);
  const account = useStore(accountStore);
  const consent = useStore(consentStore);
  // Le parcours reste affiché jusqu'au bout : connecté, il peut encore demander le prénom.
  const [inFlow, setInFlow] = useState(false);
  const signingIn = inFlow || (account?.configured === true && !account.signed_in);
  const close = () => {
    setInFlow(false);
    accountDialogOpen.set(false);
  };

  useEffect(() => {
    if (!open) return;
    void loadAccount(true).then(() => Promise.all([loadUsage(), loadReferral()]));
  }, [open]);

  const done = (view: AccountView) => {
    close();
    const name = firstNameOf(view);
    notify(
      "ok",
      name
        ? t("account.signIn.welcomeName", { name })
        : t("account.signIn.welcome", { email: view.email ?? "" }),
    );
    void loadUsage();
  };

  return (
    <Dialog
      open={open}
      onClose={close}
      width={signingIn ? "sm" : "md"}
      title={signingIn ? t("account.signIn.title") : t("account.title")}
      actions={
        <Button variant="ghost" onClick={close}>
          {t("dialogs.close")}
        </Button>
      }
    >
      <section aria-label={t("account.section")} className="flex flex-col gap-3">
        {!account?.configured ? (
          <p className="text-sm text-fg-muted">{t("account.notConfigured")}</p>
        ) : signingIn ? (
          <SignInFlow onStart={() => setInFlow(true)} onDone={done} />
        ) : (
          <SignedIn account={account} />
        )}
      </section>
      <section className="flex flex-col gap-1 border-t border-border pt-3">
        <Tooltip label={t("account.telemetry.hint")} side="top">
          <h3 className="self-start text-2xs font-semibold text-fg-muted">
            {t("account.telemetry.title")}
          </h3>
        </Tooltip>
        <Toggle
          label={t("account.telemetry.toggle")}
          checked={consent === true}
          onChange={(on) => void setConsent(on)}
        />
      </section>
    </Dialog>
  );
}

function SignedIn({ account }: { account: AccountView }) {
  const { t } = useTranslation();
  const usage = useStore(usageStore);
  const plan = planOf(account);
  const name = firstNameOf(account);
  return (
    <div className="flex flex-col gap-3">
      <div className="ticket flex items-center gap-3">
        <span className="ticket-shine" aria-hidden />
        <span className="avatar h-11 w-11 text-md" aria-hidden>
          {initialOf(name ?? account.email)}
        </span>
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="truncate text-md font-semibold">{greetingOf(name)}</span>
          <span className="ticket-muted truncate text-2xs">
            {account.email} · {t("account.plan", { plan: tk(`account.plans.${plan}`) })}
            {account.access.status === "grace" &&
              ` · ${t("account.grace", { days: Math.max(1, Math.ceil(account.access.seconds_left / 86400)) })}`}
          </span>
        </div>
        <Button variant="ghost" className="text-(--ticket-fg)!" onClick={() => void signOut()}>
          {t("account.signOut")}
        </Button>
      </div>
      <FirstNameField current={account.first_name} />
      {usage.state === "loading" && (
        <p className="text-2xs text-fg-muted">{t("account.loading")}</p>
      )}
      {usage.state === "error" && (
        <p role="status" className="text-2xs text-fg-muted">
          {t("account.usageError")}
        </p>
      )}
      {usage.state === "ready" && <UsageView usage={usage.usage} />}
      {account.pricing_available && (
        <div className="flex flex-wrap gap-2">
          <Button onClick={() => openBuyCredits("account")}>{t("account.credits.buy")}</Button>
          <Button
            variant={plan === "free" ? "secondary" : "ghost"}
            onClick={() => void openPricing("account")}
          >
            {t("account.seePlans")}
          </Button>
        </div>
      )}
      <ReferralView />
    </div>
  );
}

/** Code de parrainage et ce qu'il rapporte, copiable d'un clic ; le détail vit sur le site. */
function ReferralView() {
  const { t } = useTranslation();
  const referral = useStore(referralStore);
  if (!referral) return null;
  const copy = () => {
    void navigator.clipboard
      .writeText(referral.url)
      .then(() => notify("ok", t("account.referral.copied")))
      .catch(() => notify("error", t("account.referral.copyFailed")));
  };
  return (
    <section
      aria-label={t("account.referral.title")}
      className="flex flex-col gap-1.5 border-t border-border pt-3"
    >
      <div className="flex items-center gap-2">
        <h3 className="text-2xs font-semibold text-fg-muted">{t("account.referral.title")}</h3>
        <Tooltip
          label={t("account.referral.hint", { n: formatCredits(REFERRAL_CREDITS) })}
          side="top"
        >
          <span className="tabular text-2xs text-fg-muted">
            {t("account.referral.reward", { n: formatCredits(REFERRAL_CREDITS) })}
          </span>
        </Tooltip>
      </div>
      <div className="flex items-center gap-2">
        <code className="selectable tabular rounded-sm bg-surface-raised px-2 py-1 text-sm tracking-widest text-fg">
          {referral.code}
        </code>
        <Button variant="secondary" onClick={copy}>
          {t("account.referral.copy")}
        </Button>
        <Button variant="ghost" onClick={() => void openSitePage("referral")}>
          {t("account.referral.more")}
        </Button>
        {referral.rewarded > 0 && (
          <span className="tabular ml-auto text-2xs text-fg-muted">
            {t("account.referral.rewarded", { count: referral.rewarded })}
          </span>
        )}
      </div>
    </section>
  );
}

/** Prénom de l'accueil (« Bonjour … ») : enregistré en quittant le champ ou avec Entrée. */
function FirstNameField({ current }: { current: string | null }) {
  const { t } = useTranslation();
  const [value, setValue] = useState(current ?? "");
  useEffect(() => setValue(current ?? ""), [current]);
  const commit = () => {
    if (value.trim() !== (current ?? "")) void saveFirstName(value);
  };
  return (
    <label className="flex items-center gap-3 text-sm text-fg-muted">
      <span className="w-20 shrink-0">{t("account.firstName")}</span>
      <input
        autoComplete="given-name"
        maxLength={40}
        value={value}
        onChange={(e) => setValue(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") e.currentTarget.blur();
        }}
        placeholder={t("account.firstNamePlaceholder")}
        className="h-8 flex-1 field px-2.5 text-sm text-fg outline-none placeholder:text-fg-subtle"
      />
    </label>
  );
}
