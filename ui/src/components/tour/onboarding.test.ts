import { describe, expect, it, vi } from "vitest";

vi.mock("../../bindings", () => ({ commands: {}, events: {} }));

import { EMPTY_ONBOARDING, parseOnboarding } from "./onboarding";
import { shouldShowTip } from "./tips";

describe("ce que l'utilisateur a déjà vu", () => {
  it("un fichier absent ou abîmé vaut « rien vu »", () => {
    expect(parseOnboarding(null)).toEqual(EMPTY_ONBOARDING);
    expect(parseOnboarding("{pas du json")).toEqual(EMPTY_ONBOARDING);
    expect(parseOnboarding("[]")).toEqual(EMPTY_ONBOARDING);
  });

  it("garde la découverte vue et les astuces valides", () => {
    const parsed = parseOnboarding(JSON.stringify({ tourSeen: true, tips: ["firstClip", 3] }));
    expect(parsed).toEqual({ tourSeen: true, tips: ["firstClip"] });
  });

  it("une astuce ne se montre qu'une fois, et jamais pendant la découverte", () => {
    expect(shouldShowTip("firstClip", [], false)).toBe(true);
    expect(shouldShowTip("firstClip", ["firstClip"], false)).toBe(false);
    expect(shouldShowTip("firstClip", [], true)).toBe(false);
  });
});
