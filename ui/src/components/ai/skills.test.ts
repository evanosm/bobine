import { describe, expect, it } from "vitest";
import type { ExtensionView } from "../../bindings";
import {
  availableSkills,
  effectiveSkills,
  MAX_SKILLS,
  type SkillOption,
  skillsSummary,
  toggleSkill,
} from "./skills";

function ext(
  id: string,
  options: { kind?: "skill" | "theme"; enabled?: boolean; supported?: boolean } = {},
): ExtensionView {
  return {
    extension: {
      id,
      kind: options.kind ?? "skill",
      version: "1.0.0",
      name: { en: `${id} name` },
      description: {},
      author: "",
      enabled: options.enabled ?? true,
      source: { type: "file" },
      permissions: [],
    },
    supported: options.supported ?? true,
    has_main: false,
    ui: null,
    contributes: { commands: [], panels: [], menus: [], settings: [] },
  } as unknown as ExtensionView;
}

const options = (...ids: string[]): SkillOption[] => ids.map((id) => ({ id, name: id }));

describe("sélecteur de skills de Bob", () => {
  it("ne propose que les skills installés, activés et compatibles", () => {
    const list = [
      ext("a.podcast"),
      ext("b.off", { enabled: false }),
      ext("c.future", { supported: false }),
      ext("d.theme", { kind: "theme" }),
    ];
    expect(availableSkills(list).map((s) => s.id)).toEqual(["a.podcast"]);
  });

  it("un skill désinstallé ou désactivé sort du choix sans erreur", () => {
    expect(effectiveSkills(["gone", "a"], options("a", "b")).map((s) => s.id)).toEqual(["a"]);
  });

  it("cocher ajoute, décocher retire, et un id inconnu ne change rien", () => {
    const available = options("a", "b");
    expect(toggleSkill([], available, "a")).toEqual(["a"]);
    expect(toggleSkill(["a", "b"], available, "a")).toEqual(["b"]);
    expect(toggleSkill(["a"], available, "unknown")).toEqual(["a"]);
  });

  it("refuse un sixième skill et nettoie les ids disparus en enregistrant", () => {
    const available = options("a", "b", "c", "d", "e", "f");
    const five = ["a", "b", "c", "d", "e"];
    expect(toggleSkill(five, available, "f")).toEqual(five);
    expect(toggleSkill(["gone", "a"], available, "b")).toEqual(["a", "b"]);
    expect(effectiveSkills(["a", "b", "c", "d", "e", "f"], available)).toHaveLength(MAX_SKILLS);
  });

  it("le bouton dit aucun style, le nom du seul style, ou leur nombre", () => {
    expect(skillsSummary([])).toEqual({ kind: "none" });
    expect(skillsSummary(options("Podcast"))).toEqual({ kind: "one", name: "Podcast" });
    expect(skillsSummary(options("a", "b"))).toEqual({ kind: "many", count: 2 });
  });
});
