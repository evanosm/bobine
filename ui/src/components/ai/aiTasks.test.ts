import { describe, expect, it } from "vitest";
import i18n from "../../i18n";
import { taskFailureText } from "./aiTasks";

describe("échecs des tâches de fond de l'IA", () => {
  it("affiche tel quel le détail d'un effet dépassé, déjà dans la langue de l'interface", () => {
    const detail = "Le clip « Intro » a bougé depuis la demande.";
    expect(taskFailureText({ code: "effect_outdated", detail }, "effect")).toBe(detail);
  });

  it("traduit les autres codes, jamais le détail technique", () => {
    const text = taskFailureText({ code: "credits_exhausted", detail: "HTTP 402" }, "derush");
    expect(text).toBe(i18n.t("aiTasks.errors.credits_exhausted"));
    expect(text).not.toContain("402");
  });

  it("garde le détail d'un échec d'effet, mais pas celui d'un dérush", () => {
    expect(taskFailureText({ code: "failed", detail: "Aucun gabarit." }, "effect")).toBe(
      "Aucun gabarit.",
    );
    expect(taskFailureText({ code: "failed", detail: "boom" }, "derush")).toBe(
      i18n.t("aiTasks.errors.failed"),
    );
  });

  it("répond par un échec générique à une erreur inattendue", () => {
    expect(taskFailureText(new Error("x"), "effect")).toBe(i18n.t("aiTasks.errors.failed"));
  });
});
