import { useTranslation } from "react-i18next";
import { tk } from "../../i18n";
import { useStore } from "../../lib/store";
import { CardIcon, ExternalIcon, GiftIcon, SignOutIcon, SparklesIcon, UserIcon } from "../ui/icons";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "../ui/Menu";
import {
  accountStore,
  firstNameOf,
  greetingOf,
  initialOf,
  loadUsage,
  openAccount,
  openBuyCredits,
  openPricing,
  openSitePage,
  planOf,
  signOut,
  usageStore,
} from "./account";
import { trialDaysLeft } from "./conversion";
import { creditsLeftOf, creditsStage, formatCredits } from "./credits";
import { Balance, MonthMeter, renewDate } from "./Usage";

/**
 * Compte dans la barre du haut (docs/ux-refonte/connexion.md) : « Se connecter » tant qu'on ne
 * l'est pas ; connecté, une pastille prénom + offre + avatar, qui ouvre un menu en billet de
 * pellicule (salut, adresse, offre), les compteurs du mois, l'offre, l'abonnement, le parrainage
 * et la déconnexion. Rien sans services de compte.
 */
export function AccountMenu() {
  const { t, i18n } = useTranslation();
  const account = useStore(accountStore);
  const usage = useStore(usageStore);
  if (!account?.configured) return null;

  if (!account.signed_in) {
    return (
      <button type="button" onClick={openAccount} className="account-pill press pr-3! pl-1!">
        <span className="flex h-6 w-6 items-center justify-center rounded-full bg-hover text-fg-muted">
          <UserIcon size={13} aria-hidden />
        </span>
        <span className="font-medium">{t("account.menu.signIn")}</span>
      </button>
    );
  }

  const name = firstNameOf(account);
  const plan = planOf(account);
  const planName = tk(`account.plans.${plan}`);
  const trial = usage.state === "ready" ? usage.usage.trial : null;
  const trialDays = trial ? trialDaysLeft(trial.ends_at, Date.now()) : 0;
  const graceDays =
    account.access.status === "grace"
      ? Math.max(1, Math.ceil(account.access.seconds_left / 86400))
      : null;
  const grace = graceDays !== null;
  // La pastille reste calme : le solde n'y paraît que s'il est bas ou vide.
  const stage = usage.state === "ready" ? creditsStage(usage.usage) : null;
  const left = usage.state === "ready" ? creditsLeftOf(usage.usage) : null;
  const renews = usage.state === "ready" ? renewDate(usage.usage.period_end, i18n.language) : null;
  const badge =
    stage && left !== null
      ? t("account.credits.balance", { count: left, n: formatCredits(left) })
      : trial
        ? t("account.menu.trialBadge", { count: trialDays })
        : planName;
  const tone = trial ? "trial" : plan === "free" ? "free" : "paid";
  const initial = initialOf(name ?? account.email);

  return (
    <Menu
      onOpenChange={(open) => {
        if (open && usage.state !== "loading") void loadUsage();
      }}
    >
      <MenuTrigger asChild>
        <button
          type="button"
          aria-label={t("account.menu.trigger", { email: account.email ?? "", plan: badge })}
          className="account-pill press"
        >
          {name && <span className="max-w-28 truncate font-medium">{name}</span>}
          <span className="plan-chip" data-tone={tone}>
            {(grace || stage) && (
              <span className="h-1.5 w-1.5 rounded-full bg-warning" aria-hidden />
            )}
            {badge}
          </span>
          <span className="avatar h-6 w-6 text-2xs" aria-hidden>
            {initial}
          </span>
        </button>
      </MenuTrigger>
      <MenuContent align="end" className="w-76">
        <div className="ticket mb-1.5 flex flex-col gap-3">
          <span className="ticket-shine" aria-hidden />
          <div className="flex items-center justify-between" aria-hidden>
            <span className="ticket-edge">{t("app.name")}</span>
            <span className="ticket-edge tabular">
              {new Date().toLocaleDateString(undefined, { month: "short", year: "numeric" })}
            </span>
          </div>
          <div className="flex items-center gap-3">
            <span className="avatar h-11 w-11 text-md" aria-hidden>
              {initial}
            </span>
            <div className="flex min-w-0 flex-col gap-0.5">
              <span className="truncate text-md font-semibold">{greetingOf(name)}</span>
              <span className="ticket-muted truncate text-2xs">{account.email}</span>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="plan-chip" data-tone={tone === "free" ? "free" : "paid"}>
              {tone !== "free" && <span className="live-dot" aria-hidden />}
              {t("account.plan", { plan: planName })}
            </span>
            {trial && (
              <span className="plan-chip">{t("account.trial.title", { count: trialDays })}</span>
            )}
            {grace && (
              <span className="plan-chip text-warning!">
                {t("account.grace", { days: graceDays })}
              </span>
            )}
          </div>
        </div>
        {usage.state === "ready" && usage.usage.credits && (
          <div className="flex flex-col gap-2.5 rounded-md bg-hover px-2 py-2.5">
            <div className="flex items-baseline justify-between gap-2">
              <Balance usage={usage.usage} className="text-md font-semibold text-fg" />
              {renews && (
                <span className="text-2xs text-fg-muted">
                  {t("account.credits.renewsShort", { date: renews })}
                </span>
              )}
            </div>
            <MonthMeter usage={usage.usage} />
          </div>
        )}
        {usage.state === "error" && (
          <p className="px-2 pb-1 text-2xs text-fg-muted">{t("account.usageError")}</p>
        )}
        {account.pricing_available && (
          <>
            <MenuSeparator />
            <MenuItem onSelect={() => void openPricing("account_menu")}>
              <span className="flex items-center gap-2">
                <SparklesIcon size={16} className="text-fg-muted" aria-hidden />
                {plan === "free" || trial ? t("account.seePlans") : t("account.menu.changePlan")}
              </span>
            </MenuItem>
            <MenuItem onSelect={() => openBuyCredits("account_menu")}>
              <span className="flex items-center gap-2">
                <span className="w-4" aria-hidden />
                {t("account.credits.buy")}
              </span>
            </MenuItem>
            <MenuItem onSelect={() => void openSitePage("account")}>
              <span className="flex items-center gap-2">
                <CardIcon size={16} className="text-fg-muted" aria-hidden />
                <span className="flex-1">{t("account.menu.billing")}</span>
                <ExternalIcon size={12} className="text-fg-subtle" aria-hidden />
              </span>
            </MenuItem>
            <MenuItem onSelect={() => void openSitePage("referral")}>
              <span className="flex items-center gap-2">
                <GiftIcon size={16} className="text-fg-muted" aria-hidden />
                <span className="flex-1">{t("account.menu.referral")}</span>
                <ExternalIcon size={12} className="text-fg-subtle" aria-hidden />
              </span>
            </MenuItem>
          </>
        )}
        <MenuSeparator />
        <MenuItem onSelect={openAccount}>
          <span className="flex items-center gap-2">
            <UserIcon size={16} className="text-fg-muted" aria-hidden />
            {t("account.menu.details")}
          </span>
        </MenuItem>
        <MenuItem onSelect={() => void signOut()}>
          <span className="flex items-center gap-2">
            <SignOutIcon size={16} className="text-fg-muted" aria-hidden />
            {t("account.signOut")}
          </span>
        </MenuItem>
      </MenuContent>
    </Menu>
  );
}
