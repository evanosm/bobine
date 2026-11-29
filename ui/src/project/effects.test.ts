import { describe, expect, it } from "vitest";
import type { Clip, ClipEffect, EffectInfo, Sequence } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import {
  CATEGORY_OF,
  EFFECT_TILES,
  effectGroups,
  LOOK_TILES,
  matchingPreset,
  punchInTime,
  tileCommands,
} from "./effects";
import { effectProp, propKey, sameProp } from "./props";

const second = FLICKS_PER_SECOND;

function clip(id: string, start: number, duration: number): Clip {
  return {
    id,
    source: { type: "media", id: "m" },
    timeline_start: start * second,
    duration: duration * second,
  } as unknown as Clip;
}

const sequence = { fps: { num: 25, den: 1 } } as unknown as Sequence;

describe("vignettes du panneau Effets", () => {
  it("le zoom d'impact part de la tête de lecture quand elle est dans le clip", () => {
    const c = clip("c1", 10, 4);
    expect(punchInTime(c, 11, sequence)).toBe(1 * second);
  });

  it("le zoom d'impact part du début du clip si la tête est ailleurs ou trop près de la fin", () => {
    const c = clip("c1", 10, 4);
    expect(punchInTime(c, 2, sequence)).toBe(0);
    expect(punchInTime(c, 13.96, sequence)).toBe(0);
  });

  it("un clic pose un seul effet, avec le même id, sur tous les clips choisis", () => {
    const shake = EFFECT_TILES.find((t) => t.kind === "shake");
    if (!shake) throw new Error("vignette Tremblement absente");
    const list = tileCommands(shake, [clip("a", 0, 2), clip("b", 2, 2)], sequence, 0, "fx");
    expect(list).toEqual([
      {
        type: "AddEffect",
        clips: ["a", "b"],
        effect: "fx",
        kind: "shake",
        preset: null,
        index: null,
      },
    ]);
  });

  it("une vignette de filtre pose le filtre avec son look", () => {
    const vintage = LOOK_TILES.find((t) => t.preset === "vintage");
    if (!vintage) throw new Error("look Vintage absent");
    const [command] = tileCommands(vintage, [clip("a", 0, 2)], sequence, 0, "fx");
    expect(command).toMatchObject({ type: "AddEffect", kind: "filter", preset: "vintage" });
  });
});

describe("préréglage allumé dans l'Inspector", () => {
  const info = {
    kind: "gaussian_blur",
    params: [],
    options: [],
    presets: [
      { id: "light", values: { radius: 4 }, options: {} },
      { id: "medium", values: { radius: 12 }, options: {} },
    ],
    tap_in: "medium",
  } as unknown as EffectInfo;
  const blur = (radius: ClipEffect["params"][string]): ClipEffect =>
    ({
      id: "fx",
      kind: "gaussian_blur",
      enabled: true,
      seed: 1,
      params: { radius },
      options: {},
    }) as ClipEffect;

  it("se déduit des valeurs de l'effet", () => {
    expect(matchingPreset(blur({ type: "static", value: 12 }), info)).toBe("medium");
    expect(matchingPreset(blur({ type: "static", value: 7 }), info)).toBeNull();
  });

  it("aucun préréglage n'est allumé quand le paramètre est animé", () => {
    const animated = blur({
      type: "keyframed",
      value: [{ time: 0, value: 12, easing: { type: "linear" } }],
    });
    expect(matchingPreset(animated, info)).toBeNull();
  });
});

describe("chemin d'un paramètre d'effet", () => {
  it("se compare par sa clé, pas par identité d'objet", () => {
    expect(sameProp(effectProp("fx", "radius"), effectProp("fx", "radius"))).toBe(true);
    expect(propKey(effectProp("fx", "radius"))).toBe("effect:fx:radius");
  });
});

describe("catégories du panneau Effets", () => {
  it("donne une catégorie à chaque effet et à chaque filtre", () => {
    for (const tile of [...EFFECT_TILES, ...LOOK_TILES])
      expect(CATEGORY_OF[tile.kind]).toBeDefined();
  });

  it("montre chaque vignette une seule fois, sans en perdre", () => {
    const shown = effectGroups().flatMap((group) => group.tiles.map((tile) => tile.id));
    const all = [...EFFECT_TILES, ...LOOK_TILES].map((tile) => tile.id);
    expect(shown.slice().sort()).toEqual(all.slice().sort());
  });

  it("range les filtres ensemble et garde l'ordre des catégories", () => {
    const groups = effectGroups();
    expect(groups.map((g) => g.category)).toEqual([
      "motion",
      "blur",
      "color",
      "looks",
      "light",
      "stylize",
      "keying",
    ]);
    expect(groups.find((g) => g.category === "looks")?.tiles).toEqual(LOOK_TILES);
  });
});
