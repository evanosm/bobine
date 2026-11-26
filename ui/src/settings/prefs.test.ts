import { describe, expect, it } from "vitest";
import en from "../../locales/en.json";
import fr from "../../locales/fr.json";
import { ALL_PREF_DEFS } from "./defs";
import { pref, setPref } from "./prefs";

function has(json: unknown, key: string): boolean {
  let node: unknown = json;
  for (const part of key.split(".")) {
    if (typeof node !== "object" || node === null || !(part in node)) return false;
    node = (node as Record<string, unknown>)[part];
  }
  return typeof node === "string";
}

describe("préférences", () => {
  it("chaque réglage a une clé unique et un libellé traduit en français et en anglais", () => {
    const keys = ALL_PREF_DEFS.map((def) => def.key);
    expect(new Set(keys).size).toBe(keys.length);
    for (const def of ALL_PREF_DEFS) {
      expect(has(fr, def.labelKey), def.labelKey).toBe(true);
      expect(has(en, def.labelKey), def.labelKey).toBe(true);
      if (def.type === "choice")
        for (const c of def.choices) expect(has(fr, c.labelKey), c.labelKey).toBe(true);
    }
  });

  it("une valeur hors des bornes ou d'un mauvais type est refusée", () => {
    setPref("general.recoveryDays", 500);
    expect(pref("general.recoveryDays")).toBe(14);
    setPref("general.detail", "nimporte");
    expect(pref("general.detail")).toBe("essential");
    setPref("general.detail", "expert");
    expect(pref("general.detail")).toBe("expert");
  });
});
