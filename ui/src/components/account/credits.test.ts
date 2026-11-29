import { describe, expect, it } from "vitest";
import type { MonthlyUsage_Serialize as Usage } from "../../bindings";
import {
  calibrated,
  clampPackAmount,
  creditPriceCents,
  creditsLeftOf,
  creditsStage,
  exceedsBalance,
  nextPackTier,
  PACK_CHOICES,
  PACK_MAX_EUR,
  PACK_MIN_EUR,
  PACK_TIERS,
  packBonus,
  packBonusCredits,
  packCredits,
  RECOMMENDED_PACK,
  readCustomAmount,
  shownEstimate,
  withDemand,
} from "./credits";

function usage(month: { used: number; limit: number } | null, packs: number[] = []): Usage {
  return {
    plan: "pro",
    seats: 1,
    period_start: "2026-11-14T00:00:00Z",
    period_end: "2026-12-14T00:00:00Z",
    requests: { used: 0, limit: 300 },
    edit_seconds: { used: 0, limit: 0 },
    packs: packs.map((left, i) => ({
      id: `p${i}`,
      requests_left: 0,
      edit_seconds_left: 0,
      credits_left: left,
      expires_at: null,
    })),
    credits: month
      ? {
          used: month.used,
          limit: month.limit,
          left: Math.max(0, month.limit - month.used),
          factor_milli: 1000,
        }
      : null,
    subscription_status: "active",
    offers: { winback: false, annual_switch: false, pause: false },
    previous: null,
  };
}

describe("solde de crédits", () => {
  it("adds what is left of the month and of every pack", () => {
    expect(creditsLeftOf(usage({ used: 260, limit: 1500 }, [180, 20]))).toBe(1440);
  });

  it("an overdrawn month takes nothing from the packs", () => {
    expect(creditsLeftOf(usage({ used: 1520, limit: 1500 }, [50]))).toBe(50);
  });

  it("is unknown with a server that does not count in credits yet", () => {
    expect(creditsLeftOf(usage(null))).toBeNull();
    expect(creditsStage(usage(null))).toBeNull();
  });
});

describe("seuils d'alerte", () => {
  it("stays quiet above 20 % of the month left", () => {
    expect(creditsStage(usage({ used: 1199, limit: 1500 }))).toBeNull();
  });

  it("warns at 20 % of the month left when no pack covers the rest", () => {
    expect(creditsStage(usage({ used: 1200, limit: 1500 }))).toBe("creditsLow");
  });

  it("does not warn while a pack still has credits", () => {
    expect(creditsStage(usage({ used: 1400, limit: 1500 }, [250]))).toBeNull();
  });

  it("flags zero only when month and packs are both empty", () => {
    expect(creditsStage(usage({ used: 1500, limit: 1500 }))).toBe("creditsZero");
    expect(creditsStage(usage({ used: 1500, limit: 1500 }, [3]))).toBeNull();
  });
});

describe("estimation avant envoi", () => {
  it("shows the estimate only above 10 credits", () => {
    expect(shownEstimate(10)).toBeNull();
    expect(shownEstimate(12)).toBe(12);
    expect(shownEstimate(null)).toBeNull();
  });

  it("holds the request only when it would exceed the balance plus the 25-credit overdraft", () => {
    expect(exceedsBalance(60, 40, "pro")).toBe(false);
    expect(exceedsBalance(66, 40, "pro")).toBe(true);
    expect(exceedsBalance(66, null, "pro")).toBe(false);
    expect(exceedsBalance(null, 0, "pro")).toBe(false);
  });

  it("gives the free plan a 10-credit overdraft only", () => {
    expect(exceedsBalance(50, 40, "free")).toBe(false);
    expect(exceedsBalance(51, 40, "free")).toBe(true);
  });

  it("recalibrates on the median of past demands, between half and double", () => {
    expect(calibrated(10, [])).toBe(10);
    expect(calibrated(10, [1.5, 1.2, 1.4])).toBe(14);
    expect(calibrated(10, [5, 6, 9])).toBe(20);
    expect(calibrated(10, [0.1, 0.2])).toBe(5);
  });

  it("keeps the last 20 demands and ignores empty ones", () => {
    let history: number[] = [];
    for (let i = 0; i < 25; i++) history = withDemand(history, 10, 10 + i);
    expect(history).toHaveLength(20);
    expect(history.at(-1)).toBe(3.4);
    expect(withDemand(history, 0, 5)).toBe(history);
  });
});

describe("pack modulable", () => {
  it("gives 25 credits per euro under 20 €", () => {
    expect(packCredits(5)).toBe(125);
    expect(packCredits(10)).toBe(250);
    expect(packCredits(19)).toBe(475);
    expect(packBonus(19)).toBe(0);
  });

  it("applies the bonus of the tier to the whole amount, same values as the server", () => {
    expect(PACK_TIERS).toEqual([
      { from: 20, bonus: 10 },
      { from: 50, bonus: 20 },
      { from: 100, bonus: 30 },
      { from: 250, bonus: 45 },
      { from: 500, bonus: 60 },
    ]);
    expect(packCredits(20)).toBe(550);
    expect(packCredits(49)).toBe(1347);
    expect(packCredits(50)).toBe(1500);
    expect(packCredits(100)).toBe(3250);
    expect(packCredits(250)).toBe(9062);
    expect(packCredits(500)).toBe(20000);
    expect(packCredits(1000)).toBe(40000);
  });

  it("keeps the amount between 5 and 1 000 €", () => {
    expect([PACK_MIN_EUR, PACK_MAX_EUR]).toEqual([5, 1000]);
    expect(clampPackAmount(2)).toBe(5);
    expect(clampPackAmount(5000)).toBe(1000);
    expect(clampPackAmount(Number.NaN)).toBe(5);
    expect(packCredits(5000)).toBe(40000);
  });

  it("makes a credit cheaper as the amount grows", () => {
    expect(creditPriceCents(10)).toBeCloseTo(4, 5);
    expect(creditPriceCents(1000)).toBeCloseTo(2.5, 5);
    expect(creditPriceCents(1000)).toBeLessThan(creditPriceCents(50));
  });
});

describe("écran d'achat", () => {
  it("offers five cards inside the bounds, the recommended one among them", () => {
    expect(PACK_CHOICES).toEqual([10, 20, 50, 100, 250]);
    for (const euros of PACK_CHOICES) {
      expect(euros).toBeGreaterThanOrEqual(PACK_MIN_EUR);
      expect(euros).toBeLessThanOrEqual(PACK_MAX_EUR);
    }
    expect(PACK_CHOICES).toContain(RECOMMENDED_PACK);
  });

  it("every card but the first opens a higher bonus than the one before", () => {
    const bonuses = PACK_CHOICES.map(packBonus);
    expect(bonuses).toEqual([0, 10, 20, 30, 45]);
  });

  it("accepts a typed amount between 5 and 1 000 €, digits only", () => {
    expect(readCustomAmount("75")).toEqual({ amount: 75, outOfRange: false });
    expect(readCustomAmount("5")).toEqual({ amount: 5, outOfRange: false });
    expect(readCustomAmount("1000")).toEqual({ amount: 1000, outOfRange: false });
    expect(readCustomAmount("1 000 €")).toEqual({ amount: 1000, outOfRange: false });
  });

  it("flags a typed amount outside the bounds, never an empty field", () => {
    expect(readCustomAmount("4")).toEqual({ amount: null, outOfRange: true });
    expect(readCustomAmount("1001")).toEqual({ amount: null, outOfRange: true });
    expect(readCustomAmount("0")).toEqual({ amount: null, outOfRange: true });
    expect(readCustomAmount("")).toEqual({ amount: null, outOfRange: false });
    expect(readCustomAmount("€")).toEqual({ amount: null, outOfRange: false });
  });

  it("counts the credits offered by the bonus", () => {
    expect(packBonusCredits(10)).toBe(0);
    expect(packBonusCredits(50)).toBe(250);
    expect(packBonusCredits(250)).toBe(2812);
  });

  it("names the next tier to reach, none past 500 €", () => {
    expect(nextPackTier(10)).toEqual({ from: 20, bonus: 10 });
    expect(nextPackTier(85)).toEqual({ from: 100, bonus: 30 });
    expect(nextPackTier(100)).toEqual({ from: 250, bonus: 45 });
    expect(nextPackTier(500)).toBeNull();
  });
});
