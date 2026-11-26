import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it } from "vitest";
import { browserLoaded, browserStore } from "../../browser/store";
import i18n from "../../i18n";
import { quickAccessPanel } from "./QuickAccessPanel";

const access = {
  id: "qa1",
  name: "Bruitages",
  color: "orange",
  path: "/sons/bruitages",
  volume: null,
  added_ms: 0,
};

describe("panneaux d'accès rapide", () => {
  beforeEach(async () => {
    await i18n.changeLanguage("fr");
    browserLoaded.set(true);
    browserStore.set((s) => ({
      ...s,
      places: [],
      config: { ...s.config, accesses: [access] },
    }));
  });

  it("prend le nom et la couleur de l'accès rapide dans l'onglet", () => {
    const def = quickAccessPanel("browser:qa1");
    expect(def?.label).toBe("Bruitages");
    expect(def?.tint).toBe("var(--color-tag-orange)");
    // Le même composant à chaque appel : le panneau n'est pas remonté à chaque rendu.
    expect(quickAccessPanel("browser:qa1")?.component).toBe(def?.component);
  });

  it("ne reconnaît que les ids de panneaux d'accès rapide bien formés", () => {
    expect(quickAccessPanel("media")).toBeUndefined();
    expect(quickAccessPanel("browser:../../etc")).toBeUndefined();
  });

  it("affiche un panneau d'accès rapide supprimé sans planter et propose de le fermer", () => {
    const def = quickAccessPanel("browser:supprime");
    expect(def?.label).toBe("Accès rapide supprimé");
    const Component = def?.component;
    expect(Component).toBeDefined();
    if (!Component) return;
    const html = renderToStaticMarkup(<Component />);
    expect(html).toContain("Accès rapide supprimé");
    expect(html).toContain("Fermer ce panneau");
  });
});
