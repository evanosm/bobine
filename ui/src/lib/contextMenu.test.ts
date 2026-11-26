import { describe, expect, it } from "vitest";
import { allowsBrowserContextMenu } from "./contextMenu";

/** Élément minimal : `closest` répond selon ce que l'élément « est ». */
function element(isTextField: boolean): EventTarget {
  return { closest: () => (isTextField ? {} : null) } as unknown as EventTarget;
}

describe("menu contextuel du navigateur", () => {
  it("bloqué partout sauf dans un champ de texte", () => {
    expect(allowsBrowserContextMenu(element(false))).toBe(false);
    expect(allowsBrowserContextMenu(element(true))).toBe(true);
  });

  it("bloqué quand la cible n'est pas un élément (document, fenêtre)", () => {
    expect(allowsBrowserContextMenu(null)).toBe(false);
    expect(allowsBrowserContextMenu({} as EventTarget)).toBe(false);
  });
});
