import { describe, expect, it } from "vitest";
import { searchTiles } from "./effectSearch";

const entries = [
  { item: "punch_in", label: "Zoom d'impact", extra: "punch in zoom" },
  { item: "gaussian_blur", label: "Flou", extra: "gaussian blur" },
  { item: "vignette", label: "Vignette", extra: "bords sombres" },
  { item: "filter:mono", label: "Noir et blanc", extra: "filtre look mono" },
];

describe("recherche du panneau Effets", () => {
  it("rend tout dans l'ordre du panneau quand la recherche est vide", () => {
    expect(searchTiles("  ", entries)).toEqual(entries.map((e) => e.item));
  });

  it("trouve un effet par son nom sans accents ni casse", () => {
    expect(searchTiles("FLOU", entries)).toEqual(["gaussian_blur"]);
  });

  it("trouve un effet par son nom anglais ou un mot voisin", () => {
    expect(searchTiles("blur", entries)).toEqual(["gaussian_blur"]);
    expect(searchTiles("sombre", entries)).toEqual(["vignette"]);
  });

  it("place un nom qui commence par la recherche avant un mot voisin", () => {
    expect(searchTiles("zoom", entries)[0]).toBe("punch_in");
    expect(searchTiles("vi", entries)[0]).toBe("vignette");
  });

  it("ne rend rien quand aucun effet ne répond", () => {
    expect(searchTiles("particules", entries)).toEqual([]);
  });
});
