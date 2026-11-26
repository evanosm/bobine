import { describe, expect, it } from "vitest";
import { formatDuration, formatSize } from "./fileAssets";
import { accessOfPanel, browserPanelId, suggestColor } from "./store";

describe("mise en forme du panneau Fichiers", () => {
  it("écrit une durée courte au dixième et une longue en minutes", () => {
    expect(formatDuration(800, "fr")).toBe("0,8 s");
    expect(formatDuration(12_400, "fr")).toBe("12 s");
    expect(formatDuration(185_000, "en")).toBe("3:05");
    expect(formatDuration(3_750_000, "en")).toBe("1:02:30");
  });

  it("écrit une taille en unités décimales, comme le Finder", () => {
    const units = ["o", "Ko", "Mo", "Go", "To"];
    expect(formatSize(512, "fr", units)).toBe("512 o");
    expect(formatSize(1_234_000, "fr", units)).toBe("1,2 Mo");
    expect(formatSize(250_000_000, "fr", units)).toBe("250 Mo");
  });
});

describe("accès rapides", () => {
  it("relie un panneau à son accès rapide par son id", () => {
    expect(browserPanelId("qa1")).toBe("browser:qa1");
    expect(accessOfPanel("browser:qa1")).toBe("qa1");
    expect(accessOfPanel("media")).toBeNull();
  });

  it("propose une couleur d'après le nom du dossier", () => {
    expect(suggestColor("SFX portes")).toBe("orange");
    expect(suggestColor("Musiques libres")).toBe("purple");
    expect(suggestColor("Rushs tournage")).toBe("blue");
    // Même nom, même couleur.
    expect(suggestColor("Divers")).toBe(suggestColor("Divers"));
  });
});
