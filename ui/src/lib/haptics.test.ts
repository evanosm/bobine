import { describe, expect, it } from "vitest";
import { createSnapFeedback, SNAP_INTERVAL_MS } from "./haptics";

describe("retour haptique d'aimantation", () => {
  it("au plus un retour par 80 ms, même si les aimantations arrivent en rafale", () => {
    let clock = 0;
    let fired = 0;
    const snap = createSnapFeedback(
      () => fired++,
      () => clock,
    );
    expect(snap()).toBe(true);
    for (clock = 10; clock < SNAP_INTERVAL_MS; clock += 10) expect(snap()).toBe(false);
    expect(fired).toBe(1);
    clock = SNAP_INTERVAL_MS;
    expect(snap()).toBe(true);
    expect(fired).toBe(2);
  });

  it("deux aimantations espacées répondent toutes les deux", () => {
    let clock = 1000;
    let fired = 0;
    const snap = createSnapFeedback(
      () => fired++,
      () => clock,
    );
    snap();
    clock += 200;
    snap();
    expect(fired).toBe(2);
  });
});
