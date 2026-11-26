import { describe, expect, it } from "vitest";
import { clip } from "../../project/fixtures.test-utils";
import { REFUSE_MS, refuseOffset, speedPill } from "./draw";
import { xToTime } from "./geometry";
import { dropMode } from "./useTimelineDrops";
import { isWheelNotch } from "./useTimelineWheel";
import { stepView } from "./viewState";

describe("zoom et défilement lissés (audit du 2026-11-24)", () => {
  it("le zoom glisse vers la cible en gardant l'instant sous le pointeur", () => {
    const from = { pxPerSecond: 40, scrollX: 10, scrollY: 0 };
    const to = { pxPerSecond: 160, scrollX: 10 + 300 / 40 - 300 / 160, scrollY: 0 };
    const anchor = xToTime(300, from);
    for (const k of [0.25, 0.5, 0.9]) {
      const mid = stepView(from, to, k, 300);
      expect(mid.pxPerSecond).toBeGreaterThan(from.pxPerSecond);
      expect(mid.pxPerSecond).toBeLessThan(to.pxPerSecond);
      expect(xToTime(300, mid)).toBeCloseTo(anchor, 9);
    }
    expect(stepView(from, to, 1, 300).pxPerSecond).toBeCloseTo(160);
  });

  it("un cran de molette glisse, le trackpad reste collé aux doigts", () => {
    expect(isWheelNotch({ deltaMode: 0, deltaX: 0, deltaY: 100 })).toBe(true);
    expect(isWheelNotch({ deltaMode: 1, deltaX: 0, deltaY: 3 })).toBe(true);
    expect(isWheelNotch({ deltaMode: 0, deltaX: 0, deltaY: 4.5 })).toBe(false);
    expect(isWheelNotch({ deltaMode: 0, deltaX: 12, deltaY: 1 })).toBe(false);
  });
});

describe("dépôt sur une place prise (audit P1-1)", () => {
  const none = { alt: false, mod: false };
  it("par défaut une nouvelle piste ; Ctrl/Cmd insère ; Alt remplace", () => {
    expect(dropMode(none, "newTrack")).toBe("newTrack");
    expect(dropMode({ alt: false, mod: true }, "newTrack")).toBe("insert");
    expect(dropMode({ alt: true, mod: false }, "newTrack")).toBe("overwrite");
  });

  it("avec le réglage « insérer », Ctrl/Cmd revient à la nouvelle piste", () => {
    expect(dropMode(none, "insert")).toBe("insert");
    expect(dropMode({ alt: false, mod: true }, "insert")).toBe("newTrack");
    expect(dropMode({ alt: true, mod: true }, "insert")).toBe("overwrite");
  });
});

describe("retour visuel sur les clips et les refus", () => {
  it("la pastille de vitesse dit 2× ; rien à vitesse normale", () => {
    const base = clip("c", "m", 0, 4);
    expect(speedPill(base, "fr")).toBeNull();
    const fast = {
      ...base,
      props: { ...base.props, speed: { type: "constant" as const, rate: 2 } },
    };
    expect(speedPill(fast, "fr")).toBe("2×");
  });

  it("le « non » d'un refus est une secousse courte qui s'amortit jusqu'à zéro", () => {
    expect(refuseOffset(0)).toBe(0);
    expect(refuseOffset(REFUSE_MS)).toBe(0);
    const peak = Math.max(...Array.from({ length: 24 }, (_, i) => Math.abs(refuseOffset(i * 10))));
    expect(peak).toBeGreaterThan(1);
    expect(peak).toBeLessThanOrEqual(4);
  });
});
