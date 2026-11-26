import { describe, expect, it } from "vitest";
import rose from "../../../extensions/themes/genez.rose/theme.json";
import { defaultTokens, resolveValue, swatchOf } from "./themePalette";

describe("vignettes du sélecteur de thème", () => {
  it("la vignette Bobine reprend les tokens par défaut de tokens.css, dans chaque mode", () => {
    // Sombre : --color-bg = neutral-950 = oklch(15.5% chroma teinte), gris de :root (0.004, 60).
    expect(swatchOf(null, "dark").bg).toBe("oklch(15.5% 0.004 60)");
    expect(swatchOf(null, "dark").accent).toBe("oklch(58.8% 0.238 23.6)");
    // Clair : les valeurs du bloc [data-theme="light"] l'emportent.
    expect(swatchOf(null, "light").bg).toBe("oklch(91.8% 0.008 70)");
    expect(swatchOf(null, "light").fg).toBe("oklch(23% 0.008 60)");
  });

  it("un thème se superpose aux tokens par défaut, ses var(--…) résolues avec ses propres valeurs", () => {
    const swatch = swatchOf(rose, "light");
    expect(swatch.bg).toBe(rose.light["--color-bg"]);
    // --color-accent-solid: var(--color-bobine-700) → la nuance ROSE, pas le rouge de Bobine.
    expect(swatch.accent).toBe(rose.light["--color-bobine-700"]);
    // En sombre, Rose ne règle que les gris : le fond par défaut prend sa teinte et sa saturation.
    expect(swatchOf(rose, "dark").bg).toBe(
      `oklch(15.5% ${rose.dark["--gray-chroma"]} ${rose.dark["--gray-hue"]})`,
    );
  });

  it("un thème qui ne règle que la teinte des gris re-teinte le fond comme dans l'app", () => {
    const swatch = swatchOf({ light: {}, dark: { "--gray-hue": "250" } }, "dark");
    expect(swatch.bg).toBe("oklch(15.5% 0.004 250)");
  });

  it("lit les blocs de tokens.css sans les commentaires ni les autres sélecteurs", () => {
    const css = `/* --color-bg: red; */
      @theme { --color-bg: var(--a); --a: blue; }
      :root { --b: 1; }
      :root[data-theme="light"] { --a: white; }
      :root[data-density="compact"] { --a: green; }`;
    const tokens = defaultTokens(css);
    expect(resolveValue("var(--color-bg)", tokens.dark)).toBe("blue");
    expect(resolveValue("var(--color-bg)", tokens.light)).toBe("white");
    expect(tokens.dark["--b"]).toBe("1");
  });

  it("une référence inconnue ou circulaire ne bloque pas la vignette", () => {
    expect(resolveValue("var(--nope)", {})).toBe("transparent");
    expect(resolveValue("var(--x, #123)", {})).toBe("#123");
    expect(resolveValue("var(--a)", { "--a": "var(--a)" })).toContain("var(--a)");
  });
});
