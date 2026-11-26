import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { nextIndex, PresetGrid } from "./PresetGrid";

describe("grille de préréglages", () => {
  it("les flèches se déplacent dans la grille sans en sortir", () => {
    expect(nextIndex("ArrowRight", 3, 8, 4)).toBe(4);
    expect(nextIndex("ArrowDown", 1, 8, 4)).toBe(5);
    expect(nextIndex("ArrowDown", 5, 8, 4)).toBe(5);
    expect(nextIndex("ArrowUp", 2, 8, 4)).toBe(2);
    expect(nextIndex("ArrowLeft", 0, 8, 4)).toBe(0);
    expect(nextIndex("End", 0, 8, 4)).toBe(7);
  });

  it("une seule vignette est dans l'ordre de tabulation, la vignette choisie est marquée", () => {
    const html = renderToStaticMarkup(
      <PresetGrid
        label="Entrée"
        items={[
          { id: "fade", label: "Fondu" },
          { id: "slide", label: "Glisse" },
        ]}
        active="slide"
        onApply={() => {}}
      />,
    );
    expect(html.match(/tabindex="0"/g)).toHaveLength(1);
    expect(html).toContain('aria-pressed="true"');
    expect(html).toContain('aria-label="Entrée"');
  });
});
