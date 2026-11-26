import { describe, expect, it } from "vitest";
import en from "../../locales/en.json";
import fr from "../../locales/fr.json";

/** Liste toutes les clés d'un objet de traduction, ex. "viewer.play". */
function keys(value: unknown, prefix = ""): string[] {
  if (typeof value !== "object" || value === null) return [prefix];
  return Object.entries(value).flatMap(([k, v]) => keys(v, prefix ? `${prefix}.${k}` : k));
}

/** Variables d'interpolation d'une chaîne, ex. ["codec"] pour "({{codec}})". */
function placeholders(text: string): string[] {
  return [...text.matchAll(/\{\{(\w+)\}\}/g)].map((m) => m[1] ?? "").sort();
}

function lookup(obj: unknown, path: string): unknown {
  return path
    .split(".")
    .reduce<unknown>((o, k) => (o as Record<string, unknown> | undefined)?.[k], obj);
}

describe("traductions FR/EN", () => {
  it("ont exactement les mêmes clés", () => {
    expect(keys(en).sort()).toEqual(keys(fr).sort());
  });

  it("n'ont aucune chaîne vide", () => {
    for (const locale of [fr, en]) {
      for (const key of keys(locale)) {
        expect(lookup(locale, key), key).not.toBe("");
      }
    }
  });

  it("utilisent les mêmes variables d'interpolation", () => {
    for (const key of keys(fr)) {
      const frText = String(lookup(fr, key));
      const enText = String(lookup(en, key));
      expect(placeholders(enText), key).toEqual(placeholders(frText));
    }
  });
});
