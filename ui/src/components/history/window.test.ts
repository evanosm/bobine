import { describe, expect, it } from "vitest";
import { scrollToShow, visibleRows } from "./window";

describe("visibleRows", () => {
  it("un historique de 5 000 étapes ne rend que les lignes visibles et une marge", () => {
    const w = visibleRows(28 * 1000, 280, 5000, 28, 10);
    expect(w).toEqual({ start: 990, end: 1021 });
  });

  it("reste dans les bornes de la liste en haut et en bas", () => {
    expect(visibleRows(0, 280, 5, 28)).toEqual({ start: 0, end: 5 });
    expect(visibleRows(-50, 280, 100, 28, 0).start).toBe(0);
  });
});

describe("scrollToShow", () => {
  it("ne bouge pas si l'étape courante se voit déjà", () => {
    expect(scrollToShow(3, 0, 280, 28)).toBe(0);
  });

  it("descend juste assez pour montrer une étape plus bas, remonte jusqu'à une étape plus haut", () => {
    expect(scrollToShow(20, 0, 280, 28)).toBe(21 * 28 - 280);
    expect(scrollToShow(2, 500, 280, 28)).toBe(56);
  });
});
