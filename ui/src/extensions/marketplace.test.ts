import { describe, expect, it } from "vitest";
import {
  catalogQuery,
  isFiltered,
  isHouse,
  isNewer,
  listingAction,
  minimumVersion,
  monogram,
} from "./marketplace";

const listing = {
  version: "1.2.0",
  installed: null,
  supported: true,
  requires: null,
};

describe("bouton d'une extension du catalogue", () => {
  it("propose d'installer une extension absente et compatible", () => {
    expect(listingAction(listing)).toEqual({ type: "install" });
  });

  it("propose la mise à jour quand le catalogue a une version plus récente", () => {
    expect(listingAction({ ...listing, installed: "1.1.9" })).toEqual({
      type: "update",
      version: "1.2.0",
    });
  });

  it("dit installé quand la version est la même ou plus récente que celle du catalogue", () => {
    expect(listingAction({ ...listing, installed: "1.2.0" })).toEqual({ type: "installed" });
    expect(listingAction({ ...listing, installed: "1.3.0" })).toEqual({ type: "installed" });
  });

  it("grise une extension que cette Bobine ne charge pas, avec la version demandée", () => {
    expect(listingAction({ ...listing, supported: false, requires: ">=0.6.0" })).toEqual({
      type: "incompatible",
      requires: ">=0.6.0",
    });
    expect(listingAction({ ...listing, supported: false })).toEqual({
      type: "incompatible",
      requires: null,
    });
  });

  it("garde installée une extension dont seule la nouvelle version est incompatible", () => {
    expect(listingAction({ ...listing, supported: false, installed: "1.0.0" })).toEqual({
      type: "installed",
    });
  });
});

describe("versions", () => {
  it("compare majeur, mineur puis correctif, en nombres", () => {
    expect(isNewer("1.10.0", "1.9.0")).toBe(true);
    expect(isNewer("1.0.0", "1.0.0")).toBe(false);
    expect(isNewer("0.9.9", "1.0.0")).toBe(false);
  });

  it("place une préversion avant la version finale", () => {
    expect(isNewer("1.0.0", "1.0.0-beta")).toBe(true);
    expect(isNewer("1.0.0-beta", "1.0.0")).toBe(false);
  });

  it("lit la version minimale d'une plage simple, rien pour une plage composée", () => {
    expect(minimumVersion(">=0.6.0")).toBe("0.6.0");
    expect(minimumVersion(" >= 0.6 ")).toBe("0.6");
    expect(minimumVersion("^0.6.0")).toBeNull();
    expect(minimumVersion(">=0.6.0, <0.8.0")).toBeNull();
  });
});

describe("filtres du catalogue", () => {
  it("envoie le texte sans espaces autour et aucune sorte pour « Tout »", () => {
    expect(catalogQuery("  rose ", "all")).toEqual(["rose", null]);
    expect(catalogQuery("", "skill")).toEqual(["", "skill"]);
  });

  it("sait si un texte ou une sorte restreint la liste", () => {
    expect(isFiltered("", "all")).toBe(false);
    expect(isFiltered("   ", "all")).toBe(false);
    expect(isFiltered("rose", "all")).toBe(true);
    expect(isFiltered("", "theme")).toBe(true);
  });
});

describe("présentation", () => {
  it("reconnaît une extension maison à son espace genez.", () => {
    expect(isHouse("genez.scaline")).toBe(true);
    expect(isHouse("someone.genez")).toBe(false);
  });

  it("prend la première lettre ou le premier chiffre du nom, en capitale", () => {
    expect(monogram("trackine")).toBe("T");
    expect(monogram("  éclat")).toBe("É");
    expect(monogram("4K Boost")).toBe("4");
    expect(monogram("")).toBe("·");
  });
});
