import { describe, expect, it } from "vitest";
import type { Clip } from "../bindings";
import { secondsToFlicks } from "../time";
import { fadePresetCommands, fadePresetOf } from "./fadePresets";

const fps = { num: 24, den: 1 };
const clip = (id: string, seconds: number, fadeIn = 0, fadeOut = 0): Clip =>
  ({
    id,
    duration: secondsToFlicks(seconds),
    props: {
      fade_in: fadeIn ? { duration: secondsToFlicks(fadeIn), curve: null } : null,
      fade_out: fadeOut ? { duration: secondsToFlicks(fadeOut), curve: null } : null,
    },
  }) as unknown as Clip;

describe("fondus en vignettes", () => {
  it("une vignette pose les deux bords en une commande par clip", () => {
    const [command] = fadePresetCommands([clip("a", 10)], 0.5, fps);
    expect(command).toMatchObject({
      type: "SetClipFade",
      clips: ["a"],
      fade_in: { duration: secondsToFlicks(0.5) },
      fade_out: { duration: secondsToFlicks(0.5) },
    });
  });

  it("un fondu ne dépasse pas la moitié d'un clip court", () => {
    const [command] = fadePresetCommands([clip("a", 1)], 1, fps);
    expect(command).toMatchObject({ fade_in: { duration: secondsToFlicks(0.5) } });
  });

  it("retrouve la vignette portée par tous les clips, rien si elles diffèrent", () => {
    expect(fadePresetOf([clip("a", 10)], fps)).toBe("none");
    expect(fadePresetOf([clip("a", 10, 0.5, 0.5), clip("b", 4, 0.5, 0.5)], fps)).toBe("medium");
    expect(fadePresetOf([clip("a", 10, 0.5, 0.5), clip("b", 4, 1, 1)], fps)).toBeNull();
    expect(fadePresetOf([clip("a", 10, 0.5, 0)], fps)).toBeNull();
  });
});
