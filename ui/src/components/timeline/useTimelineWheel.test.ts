import { describe, expect, it } from "vitest";
import { timeToX, zoomAround } from "./geometry";
import { panned, pointerAnchor, wheelZoomFactor } from "./useTimelineWheel";

describe("pincement et molette de la timeline", () => {
  it("pincer pour écarter zoome, pincer pour resserrer dézoome", () => {
    expect(wheelZoomFactor(-40)).toBeGreaterThan(1);
    expect(wheelZoomFactor(40)).toBeLessThan(1);
    expect(wheelZoomFactor(0)).toBe(1);
  });

  it("le zoom se centre sur le pointeur quand il survole les clips", () => {
    expect(pointerAnchor(350, 100, 800)).toBe(250);
    // Au-dessus des en-têtes ou hors de la zone : pas d'ancre (tête de lecture).
    expect(pointerAnchor(60, 100, 800)).toBeNull();
    expect(pointerAnchor(950, 100, 800)).toBeNull();
    const view = { pxPerSecond: 10, scrollX: 0, scrollY: 0 };
    const zoomed = zoomAround(view, 3, 250);
    // L'instant sous le pointeur reste sous le pointeur.
    expect(timeToX(25, zoomed)).toBeCloseTo(250);
  });
});

describe("glisser au clic molette", () => {
  const start = { scrollX: 10, scrollY: 50, pxPerSecond: 40 };

  it("tirer vers la gauche avance dans le temps, vers le haut descend dans les pistes", () => {
    expect(panned(start, -80, -20, 500)).toEqual({ scrollX: 12, scrollY: 70 });
  });

  it("le glisser s'arrête au début de la timeline et en bas des pistes", () => {
    expect(panned(start, 4000, 0, 500).scrollX).toBe(0);
    expect(panned(start, 0, 100, 500).scrollY).toBe(0);
    expect(panned(start, 0, -1000, 120).scrollY).toBe(120);
  });
});
