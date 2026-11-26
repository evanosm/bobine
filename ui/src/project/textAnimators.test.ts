import { describe, expect, it } from "vitest";
import en from "../../locales/en.json";
import fr from "../../locales/fr.json";
import { FLICKS_PER_SECOND } from "../time";
import {
  moveAnimator,
  newAnimator,
  nextAnimatorId,
  PATH_PRESETS,
  presetAnimators,
  presetPath,
  TITLE_PRESETS,
} from "./textAnimators";

const second = FLICKS_PER_SECOND;

describe("préréglages de titres animés", () => {
  it("chaque préréglage est un animateur dont les keyframes tiennent dans le clip", () => {
    for (const preset of TITLE_PRESETS) {
      const [a] = presetAnimators(preset, 96, second / 2);
      expect(a, preset).toBeDefined();
      for (const anim of [a?.start, a?.end, a?.offset, a?.amount]) {
        if (anim?.type !== "keyframed") continue;
        const times = anim.value.map((k) => k.time);
        expect(times[0]).toBe(0);
        expect(Math.max(...times)).toBeLessThanOrEqual(second / 2);
        expect([...times].sort((x, y) => x - y)).toEqual(times);
      }
    }
  });

  it("les distances suivent la taille du texte", () => {
    const small = presetAnimators("cascadeUp", 50, 3 * second)[0]?.position;
    const big = presetAnimators("cascadeUp", 100, 3 * second)[0]?.position;
    expect(small?.type === "static" && big?.type === "static").toBe(true);
    if (small?.type === "static" && big?.type === "static") {
      expect((big.value.y ?? 0) / (small.value.y ?? 1)).toBeCloseTo(2);
    }
  });

  it("la machine à écrire balaie le début de la plage de 0 à 100 %", () => {
    const [a] = presetAnimators("typewriter", 96, 5 * second);
    expect(a?.shape).toBe("square");
    expect(a?.start?.type).toBe("keyframed");
    if (a?.start?.type === "keyframed") {
      expect(a.start.value.map((k) => k.value)).toEqual([0, 100]);
    }
  });

  it("chaque préréglage et chaque tracé ont un nom en français et en anglais", () => {
    for (const locale of [fr, en]) {
      const presets = locale.textAnimators.presets as Record<string, string>;
      const paths = locale.textAnimators.path.presets as Record<string, string>;
      for (const preset of TITLE_PRESETS) expect(presets[preset], preset).toBeTruthy();
      for (const preset of PATH_PRESETS) expect(paths[preset], preset).toBeTruthy();
    }
  });
});

describe("pile d'animateurs", () => {
  it("un nouvel id ne reprend jamais un id existant", () => {
    const list = [newAnimator("a1"), newAnimator("a2"), newAnimator("a4")];
    expect(nextAnimatorId(list)).toBe("a5");
    expect(nextAnimatorId([newAnimator("a2")])).toBe("a3");
  });

  it("déplacer un animateur change seulement son rang", () => {
    const list = ["a", "b", "c"].map((id) => newAnimator(id));
    expect(moveAnimator(list, "c", 0).map((a) => a.id)).toEqual(["c", "a", "b"]);
    expect(moveAnimator(list, "a", 9).map((a) => a.id)).toEqual(["b", "c", "a"]);
  });
});

describe("texte sur un tracé", () => {
  it("chaque forme de départ a au moins deux points et le cercle est fermé", () => {
    for (const preset of PATH_PRESETS) {
      const path = presetPath(preset, 800);
      expect(path.points.length).toBeGreaterThanOrEqual(2);
      expect(path.closed).toBe(preset === "circle");
    }
  });
});
