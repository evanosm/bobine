import { describe, expect, it } from "vitest";
import index from "./index.css?raw";

/**
 * Défilement à la molette (hotfix 2026-11-29) : `overscroll-behavior: contain` posé sur tous les
 * éléments faisait d'un titre tronqué un piège à molette (zone de défilement horizontale qui
 * refusait de passer la molette verticale au panneau). On ne le pose que sur les conteneurs qui
 * défilent, axe par axe.
 */
describe("défilement à la molette", () => {
  it("ne contient jamais le défilement de tous les éléments", () => {
    expect(index).not.toMatch(/(^|\n)\s*\*\s*\{[^}]*overscroll-behavior/);
  });

  it("contient le défilement vertical des seuls conteneurs qui défilent verticalement", () => {
    expect(index).toMatch(
      /:where\([^)]*\.overflow-y-auto[^)]*\)\s*\{\s*overscroll-behavior-y: contain/,
    );
  });
});
