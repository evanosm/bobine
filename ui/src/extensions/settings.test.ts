import { describe, expect, it } from "vitest";
import type { SettingContribution } from "../bindings";
import { settingValue } from "./settings";

const choice: SettingContribution = {
  type: "choice",
  id: "color",
  label: { en: "Color" },
  default: "orange",
  choices: ["orange", "blue"],
};
const number: SettingContribution = {
  type: "number",
  id: "gap",
  label: { en: "Gap" },
  default: 0.5,
  min: 0,
  max: 2,
};

describe("réglages d'un plugin", () => {
  it("donne la valeur enregistrée quand elle convient", () => {
    expect(settingValue(choice, { color: "blue" })).toBe("blue");
    expect(settingValue(number, { gap: 1.5 })).toBe(1.5);
  });

  it("retombe sur la valeur par défaut si la valeur est absente, hors bornes ou d'un autre type", () => {
    expect(settingValue(choice, {})).toBe("orange");
    expect(settingValue(choice, { color: "pink" })).toBe("orange");
    expect(settingValue(number, { gap: 9 })).toBe(0.5);
    expect(settingValue(number, { gap: "1" })).toBe(0.5);
  });
});
