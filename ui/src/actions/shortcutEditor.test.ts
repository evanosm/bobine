import { describe, expect, it } from "vitest";
import {
  activePreset,
  conflictsFor,
  exportShortcuts,
  parseShortcuts,
  withActionCombos,
  withComboFreed,
} from "./shortcutEditor";
import { PRESET_IDS, PRESETS } from "./shortcutPresets";
import { type Bindings, DEFAULT_BINDINGS, mergeBindings } from "./shortcuts";

/** Combinaisons liées à plusieurs actions : { combo → ids }. */
function shared(bindings: Bindings): Record<string, string[]> {
  const byCombo: Record<string, string[]> = {};
  for (const [id, combos] of Object.entries(bindings)) {
    for (const combo of combos) byCombo[combo] = [...(byCombo[combo] ?? []), id];
  }
  return Object.fromEntries(Object.entries(byCombo).filter(([, ids]) => ids.length > 1));
}

describe("éditeur de raccourcis", () => {
  it("un préréglage ne lie jamais une même touche à deux actions de plus que Bobine", () => {
    const before = Object.keys(shared(DEFAULT_BINDINGS));
    for (const id of PRESET_IDS) {
      const merged = mergeBindings(DEFAULT_BINDINGS, PRESETS[id]);
      const after = Object.keys(shared(merged));
      expect(
        after.filter((combo) => !before.includes(combo)),
        id,
      ).toEqual([]);
    }
  });

  it("chaque action d'un préréglage existe dans les raccourcis de Bobine", () => {
    for (const id of PRESET_IDS) {
      for (const action of Object.keys(PRESETS[id])) {
        expect(DEFAULT_BINDINGS[action], `${id} : ${action}`).toBeDefined();
      }
    }
  });

  it("signale les actions qui utilisent déjà une combinaison", () => {
    expect(conflictsFor(DEFAULT_BINDINGS, "timeline.toolBlade", "mod+b")).toEqual(["timeline.cut"]);
    expect(conflictsFor(DEFAULT_BINDINGS, "timeline.cut", "mod+b")).toEqual([]);
  });

  it("redonner le raccourci d'origine à une action supprime sa surcharge", () => {
    const custom = withActionCombos({}, "timeline.toolBlade", ["c"]);
    expect(custom).toEqual({ "timeline.toolBlade": ["c"] });
    expect(withActionCombos(custom, "timeline.toolBlade", ["b"])).toEqual({});
  });

  it("libérer une combinaison la retire des autres actions sans toucher au reste", () => {
    const freed = withComboFreed({}, DEFAULT_BINDINGS, "timeline.toolBlade", "mod+b");
    expect(freed).toEqual({ "timeline.cut": [] });
  });

  it("l'export puis l'import rendent les mêmes surcharges", () => {
    const overrides = { "timeline.toolBlade": ["c"], "timeline.cut": [] };
    expect(parseShortcuts(exportShortcuts(overrides))).toEqual(overrides);
  });

  it("un import qui n'est pas action → touches est refusé", () => {
    expect(parseShortcuts("[1]")).toBeNull();
    expect(parseShortcuts("pas du json")).toBeNull();
    expect(parseShortcuts('{"timeline.cut": "mod+b"}')).toBeNull();
  });

  it("reconnaît le préréglage appliqué, ou aucun s'il y a une retouche", () => {
    expect(activePreset({})).toBe("bobine");
    expect(activePreset(PRESETS.premiere)).toBe("premiere");
    expect(activePreset({ ...PRESETS.finalcut, "timeline.toolBlade": ["c"] })).toBeNull();
  });
});
