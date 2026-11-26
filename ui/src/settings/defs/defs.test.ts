import { describe, expect, it } from "vitest";
import en from "../../../locales/en.json";
import fr from "../../../locales/fr.json";
import { PREF_SECTIONS } from "../prefs";
import { ALL_PREF_DEFS } from "./index";

function has(json: unknown, key: string): boolean {
  let node: unknown = json;
  for (const part of key.split(".")) {
    if (typeof node !== "object" || node === null || !(part in node)) return false;
    node = (node as Record<string, unknown>)[part];
  }
  return typeof node === "string";
}

describe("déclarations des réglages", () => {
  it("la valeur par défaut d'un réglage numérique est dans ses bornes", () => {
    for (const def of ALL_PREF_DEFS) {
      if (def.type !== "number") continue;
      expect(def.min, def.key).toBeLessThan(def.max);
      expect(def.default, def.key).toBeGreaterThanOrEqual(def.min);
      expect(def.default, def.key).toBeLessThanOrEqual(def.max);
    }
  });

  it("le pas d'un réglage numérique est positif et tient dans l'intervalle", () => {
    for (const def of ALL_PREF_DEFS) {
      if (def.type !== "number" || def.step === undefined) continue;
      expect(def.step, def.key).toBeGreaterThan(0);
      expect(def.step, def.key).toBeLessThanOrEqual(def.max - def.min);
    }
  });

  it("la valeur par défaut d'un choix fait partie de ses choix, sans doublon", () => {
    for (const def of ALL_PREF_DEFS) {
      if (def.type !== "choice") continue;
      const values = def.choices.map((c) => c.value);
      expect(values, def.key).toContain(def.default);
      expect(new Set(values).size, def.key).toBe(values.length);
    }
  });

  it("chaque réglage appartient à une rubrique connue de la fenêtre Réglages", () => {
    for (const def of ALL_PREF_DEFS) expect(PREF_SECTIONS, def.key).toContain(def.section);
  });

  it("l'unité d'un réglage numérique est traduite en français et en anglais", () => {
    for (const def of ALL_PREF_DEFS) {
      if (def.type !== "number" || !def.unitKey) continue;
      expect(has(fr, def.unitKey), def.unitKey).toBe(true);
      expect(has(en, def.unitKey), def.unitKey).toBe(true);
    }
  });

  it("l'aide d'un réglage, quand elle existe en français, existe aussi en anglais", () => {
    for (const def of ALL_PREF_DEFS) {
      const hint = `${def.labelKey}Hint`;
      expect(has(en, hint), hint).toBe(has(fr, hint));
    }
  });

  it("chaque choix a son libellé dans les deux langues", () => {
    for (const def of ALL_PREF_DEFS) {
      if (def.type !== "choice") continue;
      for (const c of def.choices) {
        expect(has(fr, c.labelKey), c.labelKey).toBe(true);
        expect(has(en, c.labelKey), c.labelKey).toBe(true);
      }
    }
  });
});
