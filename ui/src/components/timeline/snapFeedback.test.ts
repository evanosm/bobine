import { beforeEach, describe, expect, it, vi } from "vitest";

const fired = vi.fn();
vi.mock("../../lib/haptics", () => ({ snapFeedback: () => fired() }));

const { snapFeedbackOn } = await import("./useTimelineGestures");

describe("retour haptique de l'aimantation", () => {
  beforeEach(() => {
    snapFeedbackOn(null);
    fired.mockClear();
  });

  it("répond une fois en arrivant sur une cible, pas à chaque image du glisser", () => {
    snapFeedbackOn(2);
    snapFeedbackOn(2);
    snapFeedbackOn(2);
    expect(fired).toHaveBeenCalledTimes(1);
  });

  it("répond de nouveau sur une autre cible ou après avoir quitté la première", () => {
    snapFeedbackOn(2);
    snapFeedbackOn(5);
    snapFeedbackOn(null);
    snapFeedbackOn(5);
    expect(fired).toHaveBeenCalledTimes(3);
  });

  it("ne répond pas sans aimantation", () => {
    snapFeedbackOn(null);
    expect(fired).not.toHaveBeenCalled();
  });
});
