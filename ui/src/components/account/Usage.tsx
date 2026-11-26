import { useTranslation } from "react-i18next";
import type { MonthlyUsage_Serialize as Usage } from "../../bindings";
import { Tooltip } from "../ui/Tooltip";
import { hoursOf, usedShare } from "./account";
import { trialDaysLeft } from "./conversion";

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

export function UsageView({ usage }: { usage: Usage }) {
  const { t, i18n } = useTranslation();
  const rushes = usage.edit_seconds;
  const renews = usage.period_end ? new Date(usage.period_end) : null;
  return (
    <div className="flex flex-col gap-3 border-t border-border pt-3">
      {usage.trial && (
        <div className="flex flex-col gap-0.5">
          <p className="text-sm font-medium text-fg">
            {t("account.trial.title", { count: trialDaysLeft(usage.trial.ends_at, Date.now()) })}
          </p>
          <p className="text-2xs text-fg-muted">
            {t("account.trial.included", {
              requests: usage.requests.limit,
              hours: hoursOf(usage.edit_seconds.limit),
            })}
          </p>
        </div>
      )}
      <h3 className="text-2xs font-semibold text-fg-muted">{t("account.usage.title")}</h3>
      <Tooltip label={t("account.usage.unit")} side="top">
        <div>
          <Meter
            label={t("account.usage.requests")}
            value={t("account.usage.ofCount", {
              used: usage.requests.used,
              limit: usage.requests.limit,
            })}
            share={usedShare(usage.requests)}
          />
        </div>
      </Tooltip>
      {rushes.limit > 0 ? (
        // Un seul compteur (les demandes) ; la durée de rushes reste une simple précision.
        <p className="tabular text-2xs text-fg-muted">
          {t("account.usage.rushes")}
          {" : "}
          {t("account.usage.ofHours", {
            used: hoursOf(rushes.used),
            limit: hoursOf(rushes.limit),
          })}
        </p>
      ) : (
        <p className="text-2xs text-fg-muted">{t("account.usage.rushesNotIncluded")}</p>
      )}
      {usage.packs.map((pack) => (
        <p key={pack.id} className="tabular text-2xs text-fg-muted">
          {pack.edit_seconds_left > 0
            ? t("account.usage.pack", {
                requests: pack.requests_left,
                hours: hoursOf(pack.edit_seconds_left),
              })
            : t("account.usage.packRequests", { requests: pack.requests_left })}
        </p>
      ))}
      {renews && !Number.isNaN(renews.getTime()) && (
        <p className="text-2xs text-fg-muted">
          {t("account.usage.renews", {
            date: renews.toLocaleDateString(i18n.language, { day: "numeric", month: "long" }),
          })}
        </p>
      )}
    </div>
  );
}
