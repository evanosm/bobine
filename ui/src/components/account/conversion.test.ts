import { describe, expect, it } from "vitest";
import type { MonthlyUsage_Serialize as Usage } from "../../bindings";
import { conversionNotices, type Seen, trialDaysLeft } from "./conversion";

const NOW = Date.parse("2026-11-20T12:00:00Z");

/** Crédits du mois d'un Pro (1 500), `used` consommés. */
function credits(used: number) {
  return { used, limit: 1_500, left: Math.max(0, 1_500 - used), factor_milli: 1_000 };
}

function usage(patch: Partial<Usage> = {}): Usage {
  return {
    plan: "pro",
    seats: 1,
    period_start: "2026-11-01T00:00:00Z",
    period_end: "2026-12-01T00:00:00Z",
    requests: { used: 10, limit: 200 },
    edit_seconds: { used: 0, limit: 28_800 },
    packs: [],
    credits: null,
    subscription_status: "active",
    trial: null,
    offers: { winback: false, annual_switch: false, pause: false },
    previous: null,
    ...patch,
  };
}

describe("alertes de solde", () => {
  it("shows the low-balance notice once per period at 20 % of the month left", () => {
    const u = usage({ credits: credits(1_200) });
    const first = conversionNotices(u, {}, NOW);
    expect(first.notices).toEqual([{ kind: "creditsLow", left: 300 }]);
    expect(conversionNotices(u, first.seen, NOW).notices).toEqual([]);
    const nextMonth = usage({ credits: credits(1_200), period_start: "2026-12-01" });
    expect(conversionNotices(nextMonth, first.seen, NOW).notices).toEqual([
      { kind: "creditsLow", left: 300 },
    ]);
  });

  it("shows the zero notice once per period, even after the low-balance one", () => {
    const seen: Seen = { creditsLow: "2026-11-01T00:00:00Z" };
    const u = usage({ credits: credits(1_500) });
    const first = conversionNotices(u, seen, NOW);
    expect(first.notices).toEqual([{ kind: "creditsZero" }]);
    expect(conversionNotices(u, first.seen, NOW).notices).toEqual([]);
  });

  it("says nothing with a server that does not count in credits yet", () => {
    expect(
      conversionNotices(usage({ requests: { used: 200, limit: 200 } }), {}, NOW).notices,
    ).toEqual([]);
  });
});

describe("essai Pro", () => {
  const trial = { started_at: "2026-11-20T10:00:00Z", ends_at: "2026-11-27T10:00:00Z" };

  it("announces a trial the first time it is seen, then never again", () => {
    const u = usage({ trial, subscription_status: "trialing" });
    const first = conversionNotices(u, {}, NOW);
    expect(first.notices).toContainEqual({ kind: "trialStart" });
    expect(conversionNotices(u, first.seen, NOW).notices).toEqual([]);
  });

  it("announces the end once, when the stored end date has passed and the trial is gone", () => {
    const seen: Seen = { trialStartedAt: trial.started_at, trialEndsAt: trial.ends_at };
    const after = Date.parse("2026-11-28T00:00:00Z");
    const free = usage({ plan: "free", subscription_status: null });
    const first = conversionNotices(free, seen, after);
    expect(first.notices).toContainEqual({ kind: "trialEnd" });
    expect(conversionNotices(free, first.seen, after).notices).toEqual([]);
  });

  it("does not announce the end before the end date or after a conversion to a paid plan", () => {
    const seen: Seen = { trialStartedAt: trial.started_at, trialEndsAt: trial.ends_at };
    const free = usage({ plan: "free", subscription_status: null });
    expect(conversionNotices(free, seen, NOW).notices).toEqual([]);
    const after = Date.parse("2026-11-28T00:00:00Z");
    expect(conversionNotices(usage(), seen, after).notices).toEqual([]);
  });

  it("counts remaining days, at least one while the trial runs", () => {
    expect(trialDaysLeft(trial.ends_at, Date.parse("2026-11-20T10:00:00Z"))).toBe(7);
    expect(trialDaysLeft(trial.ends_at, Date.parse("2026-11-27T09:00:00Z"))).toBe(1);
  });
});

describe("messages retirés (0.4.3)", () => {
  it("never shows a monthly recap, even when last month had activity", () => {
    const previous = {
      period_start: "2026-10-01T00:00:00Z",
      period_end: "2026-11-01T00:00:00Z",
      requests: 42,
      edit_seconds: 7200,
    };
    const seen = { period: "2026-10-01T00:00:00Z" } as Seen;
    expect(conversionNotices(usage({ previous }), seen, NOW).notices).toEqual([]);
  });
});
