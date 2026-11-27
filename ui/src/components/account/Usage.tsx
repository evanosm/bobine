import { useTranslation } from "react-i18next";
import type { MonthlyUsage_Serialize as Usage } from "../../bindings";
import { Tooltip } from "../ui/Tooltip";
import { usedShare } from "./account";
import { trialDaysLeft } from "./conversion";
import { creditsLeftOf, formatCredits, monthCredits, packCreditsLeft } from "./credits";

export function Meter({ label, value, share }: { label: string; value: string; share: number }) {
  return (
    <div className="flex flex-col gap-1">
      <div className="flex items-baseline justify-between gap-2 text-sm">
        <span className="text-fg-muted">{label}</span>
        <span className="tabular text-fg">{value}</span>
      </div>
      <div
        role="progressbar"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(share * 100)}
        className="h-1 overflow-hidden rounded-full bg-track"
      >
        <div
          className="h-full origin-left bg-info transition-transform duration-(--dur-fast) ease-(--ease-out)"
          style={{ transform: `scaleX(${share})` }}
        />
      </div>
    </div>
  );
}

/** Jauge des crédits du mois : « 260 sur 1 500 utilisés ». */
export function MonthMeter({ usage }: { usage: Usage }) {
  const { t } = useTranslation();
  const month = monthCredits(usage);
  if (!month) return null;
  return (
    <Tooltip label={t("account.credits.unit")} side="top">
      <div>
        <Meter
          label={t("account.credits.month")}
          value={t("account.credits.used", {
            used: formatCredits(month.used),
            limit: formatCredits(month.limit),
          })}
          share={usedShare(month)}
        />
      </div>
    </Tooltip>
  );
}

/** « 1 240 crédits » : le solde total, mois et packs. */
export function Balance({ usage, className = "" }: { usage: Usage; className?: string }) {
  const { t } = useTranslation();
  const left = creditsLeftOf(usage);
  if (left === null) return null;
  return (
    <p className={`tabular ${className}`}>
      {t("account.credits.balance", { count: left, n: formatCredits(left) })}
    </p>
  );
}

/** « le 14 décembre » : jour où les crédits du mois reviennent, `null` si inconnu. */
export function renewDate(iso: string | null, language: string): string | null {
  const date = iso ? new Date(iso) : null;
  if (!date || Number.isNaN(date.getTime())) return null;
  return date.toLocaleDateString(language, { day: "numeric", month: "long" });
}

export function UsageView({ usage }: { usage: Usage }) {
  const { t, i18n } = useTranslation();
  const month = monthCredits(usage);
  const packs = packCreditsLeft(usage);
  const renews = renewDate(usage.period_end, i18n.language);
  return (
    <div className="flex flex-col gap-3 border-t border-border pt-3">
      {usage.trial && (
        <div className="flex flex-col gap-0.5">
          <p className="text-sm font-medium text-fg">
            {t("account.trial.title", { count: trialDaysLeft(usage.trial.ends_at, Date.now()) })}
          </p>
          {month && (
            <p className="tabular text-2xs text-fg-muted">
              {t("account.trial.included", { count: month.limit, n: formatCredits(month.limit) })}
            </p>
          )}
        </div>
      )}
      {month ? (
        <>
          <div className="flex items-baseline justify-between gap-2">
            <h3 className="text-2xs font-semibold text-fg-muted">{t("account.credits.title")}</h3>
            <Balance usage={usage} className="text-md font-semibold text-fg" />
          </div>
          <MonthMeter usage={usage} />
          {packs > 0 && (
            <p className="tabular text-2xs text-fg-muted">
              {t("account.credits.packs", { count: packs, n: formatCredits(packs) })}
            </p>
          )}
          {renews && (
            <p className="text-2xs text-fg-muted">
              {t("account.credits.renews", { date: renews })}
            </p>
          )}
        </>
      ) : (
        <p className="text-2xs text-fg-muted">{t("account.usageError")}</p>
      )}
    </div>
  );
}
