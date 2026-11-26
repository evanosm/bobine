import { describe, expect, it } from "vitest";
import { setPref } from "../settings/prefs";
import { isHidden } from "./registry";

describe("outils de mesure masqués", () => {
  it("les statistiques sont cachées dans une version de production", () => {
    setPref("general.detail", "essential");
    expect(isHidden("window.toggle.stats", false)).toBe(true);
  });

  it("elles réapparaissent au niveau Expert ou en développement", () => {
    setPref("general.detail", "expert");
    expect(isHidden("window.toggle.stats", false)).toBe(false);
    setPref("general.detail", "essential");
    expect(isHidden("window.toggle.stats", true)).toBe(false);
  });

  it("une action ordinaire n'est jamais masquée", () => {
    setPref("general.detail", "essential");
    expect(isHidden("edit.undo", false)).toBe(false);
  });
});
