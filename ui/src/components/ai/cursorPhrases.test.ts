import { beforeAll, describe, expect, it } from "vitest";
import i18n from "../../i18n";
import { clientLabel, cursorPhrase } from "./cursorPhrases";

describe("ce que dit le curseur d'un client MCP", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("fr");
  });

  it("un nom de client sans identifiant", () => {
    expect(clientLabel("claude-code-3f2a9c1e-77b0-4c1d-9a2e-0b6f5d4c3a21")).toBe("Claude Code");
    expect(clientLabel("cursor_a1b2c3d4e5f6a7b8")).toBe("Cursor");
    expect(clientLabel("")).toBe("MCP");
    expect(clientLabel("3f2a9c1e-77b0-4c1d-9a2e-0b6f5d4c3a21")).toBe("MCP");
  });

  it("une phrase simple par famille d'outils, jamais la commande technique", () => {
    expect(cursorPhrase({ type: "MoveClip" })).toBe("déplace un clip");
    expect(cursorPhrase({ type: "SetKeyframeEasing" })).toBe("anime un clip");
    expect(cursorPhrase({ type: "SetSequenceSettings" })).toBe("règle la composition");
    expect(cursorPhrase({ type: "Inconnue" } as never)).toBe("modifie le montage");
  });
});
