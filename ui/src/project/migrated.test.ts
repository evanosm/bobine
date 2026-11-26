import { describe, expect, it } from "vitest";
import i18n from "../i18n";
import { removedSummary } from "./migrated";

describe("removedSummary", () => {
  it("nomme chaque domaine retiré avec son nombre", () => {
    expect(removedSummary([{ domain: "tracking", count: 2 }])).toBe(
      `${i18n.t("removed.tracking")} (2)`,
    );
  });

  it("garde la clé du domaine quand aucune traduction n'existe", () => {
    expect(removedSummary([{ domain: "inconnu", count: 1 }])).toBe("inconnu (1)");
  });
});
