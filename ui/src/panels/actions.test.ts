import { describe, expect, it } from "vitest";
import { allActions, registerActions } from "../actions/registry";
import { panelActions } from "./actions";

/**
 * Critère de knowledge/04 : ajouter un panneau de test au registre suffit à le rendre
 * disponible dans le menu Fenêtre et la palette. Les deux sont construits depuis les
 * actions `window.toggle.<id>` produites ici.
 */
describe("registre de panneaux", () => {
  it("un panneau ajouté au registre devient une action du menu Fenêtre et de la palette", () => {
    const registry = [
      { id: "media", titleKey: "panels.media" },
      { id: "test-panel", titleKey: "panels.test" },
    ];
    const stop = registerActions(panelActions(registry));
    const ids = allActions().map((a) => a.id);
    expect(ids).toContain("window.toggle.test-panel");
    expect(allActions().find((a) => a.id === "window.toggle.test-panel")?.group).toBe("window");
    stop();
    expect(allActions().map((a) => a.id)).not.toContain("window.toggle.test-panel");
  });
});
