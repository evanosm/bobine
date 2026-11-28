import { beforeAll, describe, expect, it } from "vitest";
import type { Command_Deserialize } from "../../bindings";
import i18n from "../../i18n";
import { describeCommands } from "./describe";
import { summarizeCommands, summarizeGroups } from "./summary";

const add = (i: number) =>
  ({ type: "AddTextClip", id: `t${i}`, text: "Salut", at: 0 }) as unknown as Command_Deserialize;

describe("summarizeCommands", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("fr");
  });

  it("groups commands of the same kind and pluralises the counts", () => {
    const list = [
      add(1),
      add(2),
      add(3),
      { type: "DeleteClips", clips: ["a", "b"], ripple: false } as Command_Deserialize,
    ];
    expect(summarizeCommands(list)).toBe("3 éléments ajoutés, 2 clips supprimés");
  });

  it("uses the singular for one command", () => {
    expect(summarizeGroups([add(1)])).toEqual(["1 élément ajouté"]);
  });

  it("counts a text rewrite as a text change, never as a command name", () => {
    const list = [{ type: "SetTextContent", clip: "t", text: "Bonjour" }] as Command_Deserialize[];
    const text = summarizeCommands(list);
    expect(text).toBe("1 texte modifié");
    expect(text).not.toContain("SetTextContent");
  });

  it("keeps a fixed order whatever the order of the commands", () => {
    const list = [
      { type: "SplitClip", clip: "a", at: 0, new_id: "b" },
      { type: "SetClipProp", clip: "a", prop: "volume_db", value: -6 },
      add(1),
    ] as unknown as Command_Deserialize[];
    expect(summarizeGroups(list)).toEqual(["1 élément ajouté", "1 coupe", "1 réglage de son"]);
  });

  it("is empty for no command", () => {
    expect(summarizeCommands([])).toBe("");
  });
});

describe("describeCommands (texte)", () => {
  it("never shows a command name, even for an unknown change", async () => {
    await i18n.changeLanguage("fr");
    const lines = describeCommands(
      [
        { type: "SetTextContent", clip: "t", text: "Le grec à 4,50 €" },
        { type: "Nope" },
      ] as unknown as Command_Deserialize[],
      null,
    );
    expect(lines[0]).toBe("Réécrire un clip en « Le grec à 4,50 € »");
    expect(lines[1]).toBe("Autre modification");
  });
});
