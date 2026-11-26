import { describe, expect, it } from "vitest";
import defaults from "./default-shortcuts.json";
import {
  actionsForCombo,
  codeComboFromEvent,
  comboFromEvent,
  formatCombo,
  IS_MAC,
  spaceGoesToPlayback,
} from "./shortcuts";

const key = { ctrlKey: false, metaKey: false, altKey: true, shiftKey: false };

describe("raccourcis des layouts (V0)", () => {
  it("Alt+1 et Alt+2 sont lus par touche physique : ils marchent en AZERTY", () => {
    // En AZERTY, la touche « 1 » donne « & » : seule sa position (`Digit1`) est fiable.
    const combo = codeComboFromEvent({ ...key, code: "Digit1" });
    expect(combo).toBe("alt+code:digit1");
    expect(actionsForCombo(defaults, combo)).toEqual(["workspace.editing"]);
    expect(actionsForCombo(defaults, codeComboFromEvent({ ...key, code: "Digit2" }))).toEqual([
      "workspace.export",
    ]);
  });

  it("s'affichent comme une combinaison lisible", () => {
    expect(formatCombo("alt+code:digit1")).toMatch(/1$/);
  });
});

describe("raccourcis en AZERTY (audit shell-3)", () => {
  const none = { ctrlKey: false, metaKey: false, altKey: false, shiftKey: false };

  it("[ tapé avec AltGr ou Option reste « [ » : keyframe précédente", () => {
    const event = IS_MAC
      ? { ...none, key: "[", altKey: true, shiftKey: true }
      : { ...none, key: "[", ctrlKey: true, altKey: true };
    expect(actionsForCombo(defaults, comboFromEvent(event))).toEqual(["keyframes.previous"]);
  });

  it("Ctrl/Cmd+0 et Alt+X marchent par touche physique", () => {
    const mod = IS_MAC ? { metaKey: true } : { ctrlKey: true };
    expect(
      actionsForCombo(defaults, codeComboFromEvent({ ...none, ...mod, code: "Digit0" })),
    ).toEqual(["view.viewerZoomFit"]);
    expect(
      actionsForCombo(defaults, codeComboFromEvent({ ...none, altKey: true, code: "KeyX" })),
    ).toEqual(["timeline.clearInOut"]);
  });
});

describe("Espace, quel que soit le focus", () => {
  const space = { key: " ", metaKey: false, ctrlKey: false, altKey: false, shiftKey: false };

  it("lance la lecture depuis un bouton, une vignette ou une liste", () => {
    expect(spaceGoesToPlayback(space, false, false, false)).toBe(true);
  });

  it("tape un espace dans un champ de texte", () => {
    expect(spaceGoesToPlayback(space, false, false, true)).toBe(false);
  });

  it("laisse la main à l'accueil, à un menu ou à un dialog ouvert", () => {
    expect(spaceGoesToPlayback(space, true, false, false)).toBe(false);
    expect(spaceGoesToPlayback(space, false, true, false)).toBe(false);
  });

  it("ignore Espace avec un modificateur (raccourcis du système)", () => {
    expect(spaceGoesToPlayback({ ...space, metaKey: true }, false, false, false)).toBe(false);
    expect(spaceGoesToPlayback({ ...space, key: "k" }, false, false, false)).toBe(false);
  });
});
