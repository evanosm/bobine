import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import { focusInspectorSection, inspectorFocusRequest } from "../../layout/inspectorFocus";
import { Section } from "./Section";
import { readSectionOpen, writeSectionOpen } from "./sectionMemory";

/** `localStorage` en mémoire (les tests tournent sous Node, sans navigateur). */
function fakeStorage(): Map<string, string> {
  const data = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => data.set(key, value),
  });
  return data;
}

afterEach(() => vi.unstubAllGlobals());

describe("Section à niveaux", () => {
  it("l'Essentiel est ouvert, l'Avancé et l'Expert sont repliés par défaut", () => {
    fakeStorage();
    expect(readSectionOpen("a", "essential")).toBe(true);
    expect(readSectionOpen("b", "advanced")).toBe(false);
    expect(readSectionOpen("c", "expert")).toBe(false);
  });

  it("le repli choisi est mémorisé par id et gagne sur le niveau", () => {
    fakeStorage();
    writeSectionOpen("clip.speed", true);
    writeSectionOpen("clip.frame", false);
    expect(readSectionOpen("clip.speed", "advanced")).toBe(true);
    expect(readSectionOpen("clip.frame", "essential")).toBe(false);
    // Une autre section du même niveau garde son défaut.
    expect(readSectionOpen("clip.other", "advanced")).toBe(false);
  });

  it("sans stockage disponible, la section suit son niveau sans planter", () => {
    vi.stubGlobal("localStorage", {
      getItem: () => {
        throw new Error("bloqué");
      },
      setItem: () => {
        throw new Error("bloqué");
      },
    });
    expect(() => writeSectionOpen("x", true)).not.toThrow();
    expect(readSectionOpen("x", "advanced")).toBe(false);
  });

  it("une section repliée n'affiche que son titre, une section ouverte son contenu", () => {
    fakeStorage();
    const closed = renderToStaticMarkup(
      <Section id="t.closed" title="Avancé" level="advanced">
        <p>contenu</p>
      </Section>,
    );
    expect(closed).toContain('aria-expanded="false"');
    expect(closed).not.toContain("contenu");
    const open = renderToStaticMarkup(
      <Section id="t.open" title="Cadre">
        <p>contenu</p>
      </Section>,
    );
    expect(open).toContain('aria-expanded="true"');
    expect(open).toContain("contenu");
  });
});

describe("focusInspectorSection", () => {
  it("chaque demande porte un nouveau numéro, même pour la même section", () => {
    focusInspectorSection("clip.fade");
    const first = inspectorFocusRequest();
    focusInspectorSection("clip.fade");
    const second = inspectorFocusRequest();
    expect(first?.sectionId).toBe("clip.fade");
    expect(second?.sectionId).toBe("clip.fade");
    expect(second?.nonce).toBeGreaterThan(first?.nonce ?? 0);
  });
});
