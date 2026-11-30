import { describe, expect, it } from "vitest";
import { project } from "./fixtures.test-utils";
import { GROUP_PRESETS, groupPresetCommands, groupSampleKeys } from "./groupPresets";

describe("préréglages de groupe", () => {
  const texts = Object.fromEntries(groupSampleKeys().map((k) => [k, k]));

  it("chaque préréglage pose un texte par ligne dans un groupe", () => {
    for (const preset of GROUP_PRESETS) {
      const built = groupPresetCommands(project(), preset, 0, texts);
      expect(built, preset).not.toBeNull();
      const adds = built?.commands.filter((c) => c.type === "AddTextClip") ?? [];
      expect(adds.length, preset).toBeGreaterThan(0);
      expect(
        built?.commands.some((c) => c.type === "AddGroup"),
        preset,
      ).toBe(true);
    }
  });

  it("l'étiquette de nom écrit en noir sur son fond blanc", () => {
    const built = groupPresetCommands(project(), "nameTag", 0, texts);
    const first = built?.commands.find((c) => c.type === "AddTextClip");
    expect(first?.type === "AddTextClip" && first.style?.fill).toEqual({
      type: "solid",
      color: "#111111",
    });
  });
});
