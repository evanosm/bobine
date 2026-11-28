import { type FormEvent, useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { Button, IconButton } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { CheckIcon, InfoIcon } from "../ui/icons";
import { radioKeyDown, radioTabIndex } from "../ui/radioGroup";
import { buyCredits, buyCreditsOpen, openSitePage } from "./account";
import {
  creditPriceCents,
  formatCredits,
  formatEuros,
  nextPackTier,
  PACK_CHOICES,
  PACK_MAX_EUR,
  PACK_MIN_EUR,
  packBonus,
  packBonusCredits,
  packCredits,
  RECOMMENDED_PACK,
  readCustomAmount,
} from "./credits";

/**
 * Achat d'un pack modulable (docs/compte/credits.md §2.6) : cinq montants en images de pellicule
 * (le conseillé choisi à l'ouverture), un montant libre de 5 à 1 000 € en second, et le billet
 * de ce qu'on reçoit. Le serveur recalcule tout ; le paiement s'ouvre dans le navigateur.
 */
export function BuyCreditsDialog() {
  const { t } = useTranslation();
  const open = useStore(buyCreditsOpen);
  const formId = useId();
  const [amount, setAmount] = useState(RECOMMENDED_PACK);
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setAmount(RECOMMENDED_PACK);
    setTyped("");
    setBusy(false);
    setError(null);
  }, [open]);

  const custom = readCustomAmount(typed);
  const customActive = custom.amount !== null && custom.amount === amount;
  const close = () => buyCreditsOpen.set(false);

  const pickCard = (euros: number) => {
    setAmount(euros);
    setTyped("");
    setError(null);
  };
  const type = (text: string) => {
    const digits = text.replace(/\D/g, "").slice(0, 4);
    setTyped(digits);
    setError(null);
    const next = readCustomAmount(digits).amount;
    if (next !== null) setAmount(next);
  };
  const pay = async (event?: FormEvent) => {
    event?.preventDefault();
    if (busy || custom.outOfRange) return;
    setBusy(true);
    setError(null);
    const failure = await buyCredits(amount);
    setBusy(false);
    if (failure) setError(failure);
    else close();
  };

  const credits = packCredits(amount);
  const bonus = packBonus(amount);
  const next = customActive ? nextPackTier(amount) : null;
  const anyCard = PACK_CHOICES.includes(amount) && !custom.outOfRange;
  const bounds = { min: formatEuros(PACK_MIN_EUR), max: formatEuros(PACK_MAX_EUR) };

  return (
    <Dialog
      open={open}
      onClose={close}
      title={t("account.buy.title")}
      width="lg"
      actions={
        <>
          <Button variant="ghost" onClick={close}>
            {t("dialogs.cancel")}
          </Button>
          <Button
            variant="primary"
            type="submit"
            form={formId}
            disabled={busy || custom.outOfRange}
            aria-busy={busy}
            className="min-w-40 justify-center"
          >
            {busy
              ? t("account.buy.opening")
              : t("account.buy.pay", { amount: formatEuros(amount) })}
          </Button>
        </>
      }
    >
      <form id={formId} onSubmit={(e) => void pay(e)} className="flex flex-col gap-5">
        <div className="flex flex-col gap-3">
          <div
            role="radiogroup"
            aria-label={t("account.buy.amount")}
            onKeyDown={radioKeyDown}
            className="grid grid-cols-5 gap-2 pt-6"
          >
            {PACK_CHOICES.map((euros, i) => {
              const checked = anyCard && amount === euros;
              const tierBonus = packBonus(euros);
              const recommended = euros === RECOMMENDED_PACK;
              return (
                <div key={euros} className="relative">
                  {/* biome-ignore lint/a11y/useSemanticElements: image de pellicule, rôle radio explicite */}
                  <button
                    type="button"
                    role="radio"
                    aria-checked={checked}
                    aria-describedby={recommended ? `${formId}-recommended` : undefined}
                    tabIndex={radioTabIndex(checked, anyCard, i === 0)}
                    data-capture-amount={euros}
                    onClick={() => pickCard(euros)}
                    className={`film-frame flex w-full flex-col items-start gap-1 px-3 pt-7 pb-3 text-left ${
                      checked ? "film-dark" : ""
                    }`}
                  >
                    <span aria-hidden className="film-perf absolute top-2 right-16 left-3" />
                    {tierBonus > 0 && (
                      <span className="edge-num absolute top-[7px] right-3">
                        {t("account.buy.bonus", { bonus: tierBonus })}
                      </span>
                    )}
                    <span className="tabular text-xl font-semibold text-fg">
                      {formatEuros(euros)}
                    </span>
                    <span className="tabular text-2xs text-fg-muted">
                      {t("account.buy.cardCredits", { credits: formatCredits(packCredits(euros)) })}
                    </span>
                  </button>
                  {recommended && (
                    <span
                      id={`${formId}-recommended`}
                      className="plan-chip pointer-events-none absolute bottom-full left-0 mb-1.5"
                      data-tone="paid"
                    >
                      {t("account.buy.recommended")}
                    </span>
                  )}
                </div>
              );
            })}
          </div>

          <div className="flex min-h-8 items-center gap-3">
            <label
              className={`field flex h-8 w-44 items-center gap-1.5 px-2.5 text-sm transition-shadow duration-(--dur-fast) ${
                customActive ? "shadow-[inset_0_0_0_1px_var(--color-accent)]" : ""
              }`}
            >
              <input
                data-capture-custom
                inputMode="numeric"
                autoComplete="off"
                value={typed}
                placeholder={t("account.buy.custom")}
                aria-label={t("account.buy.customLabel", bounds)}
                aria-invalid={custom.outOfRange}
                aria-describedby={custom.outOfRange ? `${formId}-range` : undefined}
                onChange={(e) => type(e.target.value)}
                className="tabular min-w-0 flex-1 bg-transparent text-fg outline-none placeholder:text-fg-subtle"
              />
              <span aria-hidden className="text-fg-muted">
                €
              </span>
            </label>
            {custom.outOfRange ? (
              <p id={`${formId}-range`} role="alert" className="text-2xs text-danger-fg">
                {t("account.buy.outOfRange", bounds)}
              </p>
            ) : (
              next && (
                <p className="tabular text-2xs text-fg-muted">
                  {t("account.buy.nextTier", {
                    missing: formatEuros(next.from - amount),
                    bonus: next.bonus,
                  })}
                </p>
              )
            )}
          </div>
        </div>

        <section
          aria-label={t("account.buy.received")}
          className={`film-ticket film-dark transition-opacity duration-(--dur-fast) ${
            custom.outOfRange ? "opacity-50" : ""
          }`}
        >
          <span aria-hidden className="film-perf" />
          <div className="flex items-end justify-between gap-6 px-5 pt-8 pb-5">
            <div className="flex min-w-0 flex-col gap-2">
              <p className="edge-num">{t("account.buy.received")}</p>
              <p className="flex items-baseline gap-2">
                <span
                  key={credits}
                  className="film-figure film-figure-xl film-tick tabular inline-block"
                >
                  {formatCredits(credits)}
                </span>
                <span className="text-sm text-fg-muted">{t("account.buy.credits")}</span>
              </p>
            </div>
            <div className="tabular flex shrink-0 flex-col items-end gap-1.5 pb-1 text-2xs text-fg-muted">
              {bonus > 0 && (
                <p className="flex items-center gap-2">
                  <span className="plan-chip" data-tone="paid">
                    {t("account.buy.bonus", { bonus })}
                  </span>
                  <span className="text-fg">
                    {t("account.buy.offered", { credits: formatCredits(packBonusCredits(amount)) })}
                  </span>
                </p>
              )}
              <p>
                {t("account.buy.price", {
                  price: formatEuros(creditPriceCents(amount) / 100, 3),
                })}
              </p>
            </div>
          </div>

          <div aria-hidden className="film-tear mx-5" />

          <div className="flex flex-col gap-3 px-5 pt-4 pb-5">
            <p className="flex items-center gap-1">
              <span className="edge-num">{t("account.buy.usage")}</span>
              <IconButton size="sm" icon={InfoIcon} label={t("account.buy.usageHint")} />
            </p>
            <dl className="tabular grid grid-cols-3 gap-4">
              <UsageFigure
                value={t("account.buy.costSimple")}
                label={t("account.buy.usageSimple")}
              />
              <UsageFigure
                value={t("account.buy.costEveryday")}
                label={t("account.buy.usageEveryday")}
              />
              <UsageFigure value={t("account.buy.costBig")} label={t("account.buy.usageBig")} />
            </dl>
            <ul className="flex gap-5 text-2xs text-fg-muted">
              {[t("account.buy.validity"), t("account.buy.allModels")].map((fact) => (
                <li key={fact} className="flex items-center gap-1.5">
                  <CheckIcon size={12} aria-hidden className="text-ok" />
                  {fact}
                </li>
              ))}
            </ul>
          </div>
        </section>

        {error && (
          <p role="alert" className="text-sm text-danger-fg">
            {error}
          </p>
        )}

        <p className="text-2xs text-fg-muted">
          {t("account.buy.legalLead")}{" "}
          <button
            type="button"
            className="underline underline-offset-2 hover:text-fg"
            onClick={() => void openSitePage("terms")}
          >
            {t("account.buy.terms")}
          </button>{" "}
          {t("account.buy.legalAnd")}{" "}
          <button
            type="button"
            className="underline underline-offset-2 hover:text-fg"
            onClick={() => void openSitePage("privacy")}
          >
            {t("account.buy.privacy")}
          </button>
          .
        </p>
      </form>
    </Dialog>
  );
}

function UsageFigure({ value, label }: { value: string; label: string }) {
  return (
    <div className="flex flex-col gap-0.5">
      <dt className="order-2 text-2xs text-fg-muted">{label}</dt>
      <dd key={value} className="film-tick inline-block text-md font-semibold text-fg">
        {value}
      </dd>
    </div>
  );
}
