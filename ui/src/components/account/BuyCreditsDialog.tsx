import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useStore } from "../../lib/store";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Tooltip } from "../ui/Tooltip";
import { buyCredits, buyCreditsOpen } from "./account";
import {
  clampPackAmount,
  creditPriceCents,
  formatCredits,
  formatEuros,
  nearestStop,
  PACK_MAX_EUR,
  PACK_MIN_EUR,
  PACK_STOPS,
  PACK_TIERS,
  packBonus,
  packCredits,
} from "./credits";

/** Montant proposé à l'ouverture : le premier palier de bonus. */
const DEFAULT_AMOUNT = 20;

/**
 * Achat d'un pack modulable (docs/compte/credits.md §2.6) : un curseur de 5 à 1 000 € à paliers
 * marqués, ou le montant tapé ; crédits reçus, bonus et prix d'un crédit en direct. Le serveur
 * recalcule tout, le paiement s'ouvre dans le navigateur. DA des dialogs (billet de pellicule).
 */
export function BuyCreditsDialog() {
  const { t } = useTranslation();
  const open = useStore(buyCreditsOpen);
  const [amount, setAmount] = useState(DEFAULT_AMOUNT);
  const [typed, setTyped] = useState(String(DEFAULT_AMOUNT));
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!open) return;
    setAmount(DEFAULT_AMOUNT);
    setTyped(String(DEFAULT_AMOUNT));
  }, [open]);

  const choose = (euros: number) => {
    const next = clampPackAmount(euros);
    setAmount(next);
    setTyped(String(next));
  };
  const credits = packCredits(amount);
  const bonus = packBonus(amount);
  const close = () => buyCreditsOpen.set(false);
  const pay = async () => {
    setBusy(true);
    const ok = await buyCredits(amount);
    setBusy(false);
    if (ok) close();
  };
  const last = PACK_STOPS.length - 1;

  return (
    <Dialog
      open={open}
      onClose={close}
      title={t("account.buy.title")}
      actions={
        <>
          <Button variant="ghost" onClick={close}>
            {t("dialogs.cancel")}
          </Button>
          <Button variant="primary" disabled={busy} onClick={() => void pay()}>
            {t("account.buy.pay", { amount: formatEuros(amount) })}
          </Button>
        </>
      }
    >
      <div className="film-ticket film-dark flex flex-col gap-3 px-4 pt-6 pb-4">
        <span aria-hidden className="film-perf" />
        <div className="flex items-end justify-between gap-4">
          <div className="flex min-w-0 flex-col gap-0.5">
            <p className="text-2xs text-fg-muted">{t("account.buy.received")}</p>
            <p className="film-figure tabular text-2xl">{formatCredits(credits)}</p>
          </div>
          <div className="tabular flex flex-col items-end gap-0.5 text-sm">
            {bonus > 0 && (
              <span className="plan-chip" data-tone="paid">
                {t("account.buy.bonus", { bonus })}
              </span>
            )}
            <Tooltip label={t("account.buy.priceHint")} side="top">
              <span className="text-2xs text-fg-muted">
                {t("account.buy.price", {
                  price: formatEuros(creditPriceCents(amount) / 100, 3),
                })}
              </span>
            </Tooltip>
          </div>
        </div>
      </div>

      <div className="flex flex-col gap-2">
        <div className="flex items-center gap-3">
          <input
            type="range"
            min={0}
            max={last}
            step={1}
            value={nearestStop(amount)}
            aria-label={t("account.buy.amount")}
            aria-valuetext={formatEuros(amount)}
            onChange={(e) => choose(PACK_STOPS[Number(e.target.value)] ?? DEFAULT_AMOUNT)}
            className="flex-1 accent-(--color-accent)"
          />
          <label className="field flex h-8 w-24 items-center gap-1 px-2 text-sm">
            <input
              inputMode="numeric"
              aria-label={t("account.buy.amount")}
              value={typed}
              onChange={(e) => {
                const digits = e.target.value.replace(/\D/g, "").slice(0, 4);
                setTyped(digits);
                const n = Number(digits);
                if (n >= PACK_MIN_EUR && n <= PACK_MAX_EUR) setAmount(n);
              }}
              onBlur={() => choose(Number(typed))}
              className="tabular w-full bg-transparent text-right text-fg outline-none"
            />
            <span className="text-fg-muted">€</span>
          </label>
        </div>
        <fieldset className="flex flex-wrap gap-1.5" aria-label={t("account.buy.tiers")}>
          {PACK_TIERS.map((tier) => (
            <button
              key={tier.from}
              type="button"
              aria-pressed={bonus === tier.bonus}
              onClick={() => choose(tier.from)}
              className={`press tabular rounded-sm px-2 py-0.5 text-2xs ${
                bonus === tier.bonus
                  ? "bg-accent-subtle text-fg"
                  : "text-fg-muted hover:bg-surface-raised hover:text-fg"
              }`}
            >
              {t("account.buy.tier", { amount: formatEuros(tier.from), bonus: tier.bonus })}
            </button>
          ))}
        </fieldset>
      </div>
    </Dialog>
  );
}
