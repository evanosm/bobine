import { describe, expect, it } from "vitest";
import type { MonthlyUsage_Serialize as Usage } from "../../bindings";
import {
  conversionNotices,
  IDLE_DAYS,
  quotaStage,
  type Seen,
  shouldShowIdleTip,
  TIP_EVERY_DAYS,
  trialDaysLeft,
} from "./conversion";

const DAY = 86_400_000;
const NOW = Date.parse("2026-11-20T12:00:00Z");

function usage(patch: Partial<Usage> = {}): Usage {
  return {
    plan: "pro",
    seats: 1,
    period_start: "2026-11-01T00:00:00Z",
    period_end: "2026-12-01T00:00:00Z",
    requests: { used: 10, limit: 200 },
    edit_seconds: { used: 0, limit: 28_800 },
    packs: [],
    subscription_status: "active",
    trial: null,
    offers: { winback: false, annual_switch: false, pause: false },
    previous: null,
    ...patch,
  };
}

describe("avertissements de quota", () => {
  it("stays quiet under 80 % of the month", () => {
    expect(quotaStage(usage({ requests: { used: 159, limit: 200 } }))).toBeNull();
  });

  it("warns from 80 % when no pack covers the rest", () => {
    expect(quotaStage(usage({ requests: { used: 160, limit: 200 } }))).toBe("quota80");
  });

  it("does not warn at 80 % while a pack still has requests", () => {
    const packs = [{ id: "p", requests_left: 50, edit_seconds_left: 0, expires_at: null }];
    expect(quotaStage(usage({ requests: { used: 190, limit: 200 }, packs }))).toBeNull();
  });

  it("flags an empty quota only when month and packs are both empty", () => {
    const empty = { used: 200, limit: 200 };
    expect(quotaStage(usage({ requests: empty }))).toBe("quota0");
    const packs = [{ id: "p", requests_left: 3, edit_seconds_left: 0, expires_at: null }];
    expect(quotaStage(usage({ requests: empty, packs }))).toBeNull();
  });

  it("shows the 80 % notice once per period with the number of requests left", () => {
    const u = usage({ requests: { used: 170, limit: 200 } });
    const first = conversionNotices(u, {}, NOW);
    expect(first.notices).toEqual([{ kind: "quota80", left: 30 }]);
    expect(conversionNotices(u, first.seen, NOW).notices).toEqual([]);
    const nextMonth = usage({ requests: { used: 170, limit: 200 }, period_start: "2026-12-01" });
    expect(conversionNotices(nextMonth, first.seen, NOW).notices).toEqual([
      { kind: "quota80", left: 30 },
    ]);
  });

  it("shows the empty notice once per period, even after the 80 % one", () => {
    const seen: Seen = { quota80: "2026-11-01T00:00:00Z", period: "2026-11-01T00:00:00Z" };
    const u = usage({ requests: { used: 200, limit: 200 } });
    const first = conversionNotices(u, seen, NOW);
    expect(first.notices).toEqual([{ kind: "quota0" }]);
    expect(conversionNotices(u, first.seen, NOW).notices).toEqual([]);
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

describe("récapitulatif du mois", () => {
  const previous = {
    period_start: "2026-10-01T00:00:00Z",
    period_end: "2026-11-01T00:00:00Z",
    requests: 42,
    edit_seconds: 7200,
  };

  it("shows last month once when the period changed and there was activity", () => {
    const seen: Seen = { period: "2026-10-01T00:00:00Z" };
    const first = conversionNotices(usage({ previous }), seen, NOW);
    expect(first.notices).toEqual([{ kind: "recap", requests: 42, edit_seconds: 7200 }]);
    expect(conversionNotices(usage({ previous }), first.seen, NOW).notices).toEqual([]);
  });

  it("stays silent on the first launch and when last month had no request", () => {
    expect(conversionNotices(usage({ previous }), {}, NOW).notices).toEqual([]);
    const empty = { ...previous, requests: 0 };
    const seen: Seen = { period: "2026-10-01T00:00:00Z" };
    expect(conversionNotices(usage({ previous: empty }), seen, NOW).notices).toEqual([]);
  });
});

describe("conseil après une absence", () => {
  const last = NOW - IDLE_DAYS * DAY;

  it("shows a tip after 14 days without a request on a paid plan", () => {
    expect(shouldShowIdleTip(usage(), { lastRequestAt: last }, NOW)).toBe(true);
  });

  it("stays silent before 14 days, without any past request, or on the free plan", () => {
    expect(shouldShowIdleTip(usage(), { lastRequestAt: last + DAY }, NOW)).toBe(false);
    expect(shouldShowIdleTip(usage(), {}, NOW)).toBe(false);
    expect(shouldShowIdleTip(usage({ plan: "free" }), { lastRequestAt: last }, NOW)).toBe(false);
  });

  it("shows at most one tip every 30 days", () => {
    const recent = NOW - (TIP_EVERY_DAYS - 1) * DAY;
    expect(shouldShowIdleTip(usage(), { lastRequestAt: last, tipAt: recent }, NOW)).toBe(false);
    const old = NOW - TIP_EVERY_DAYS * DAY;
    expect(shouldShowIdleTip(usage(), { lastRequestAt: last, tipAt: old }, NOW)).toBe(true);
  });
});
