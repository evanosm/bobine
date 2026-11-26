import { describe, expect, it } from "vitest";
import { chooseBobSuggestion, countGaps, type Speech, speechOf } from "./bobSuggestion";

const talk: Speech[] = [
  { start: 0, end: 2 },
  { start: 3.5, end: 5 }, // blanc de 1,5 s avant
  { start: 5.2, end: 6 }, // 0,2 s : pas un blanc
  { start: 8, end: 9 }, // blanc de 2 s avant
];

describe("countGaps", () => {
  it("compte les blancs assez longs entre deux paroles", () => {
    expect(countGaps(talk, 0, 10, 0.8)).toBe(2);
  });

  it("ignore les petites respirations", () => {
    expect(countGaps(talk, 0, 10, 1.6)).toBe(1);
  });

  it("ne compte que la partie du blanc dans la plage du clip", () => {
    // Clip de 6,5 à 10 : il ne garde que 1,5 s du blanc de 6 à 8.
    expect(countGaps(talk, 6.5, 10, 0.8)).toBe(1);
    expect(countGaps(talk, 7.5, 10, 0.8)).toBe(0);
  });

  it("ne traite ni le début ni la fin du clip comme un blanc", () => {
    expect(countGaps([{ start: 3, end: 4 }], 0, 10, 0.8)).toBe(0);
  });

  it("accepte des paroles dans le désordre ou qui se chevauchent", () => {
    const messy = [
      { start: 3.5, end: 5 },
      { start: 0, end: 2 },
      { start: 1, end: 3 },
    ];
    expect(countGaps(messy, 0, 10, 0.4)).toBe(1);
  });
});

describe("chooseBobSuggestion", () => {
  const candidate = { clip: "c1", sourceIn: 0, sourceOut: 10, speech: talk };

  it("propose de couper les blancs d'un clip transcrit", () => {
    expect(
      chooseBobSuggestion({ candidates: [candidate], dismissed: new Set(), busy: false }),
    ).toEqual({ kind: "silences", clip: "c1", count: 2 });
  });

  it("se tait sans transcript", () => {
    expect(
      chooseBobSuggestion({
        candidates: [{ ...candidate, speech: null }],
        dismissed: new Set(),
        busy: false,
      }),
    ).toBeNull();
  });

  it("se tait pour un clip remis à plus tard", () => {
    expect(
      chooseBobSuggestion({ candidates: [candidate], dismissed: new Set(["c1"]), busy: false }),
    ).toBeNull();
  });

  it("se tait pendant un calcul ou une proposition en cours", () => {
    expect(
      chooseBobSuggestion({ candidates: [candidate], dismissed: new Set(), busy: true }),
    ).toBeNull();
  });

  it("se tait quand le clip n'a aucun blanc", () => {
    expect(
      chooseBobSuggestion({
        candidates: [{ ...candidate, sourceIn: 0, sourceOut: 2 }],
        dismissed: new Set(),
        busy: false,
      }),
    ).toBeNull();
  });
});

describe("speechOf", () => {
  it("prend les mots datés, sinon la phrase entière", () => {
    expect(
      speechOf([
        {
          start: 0,
          end: 2,
          words: [
            { start: 0, end: 1 },
            { start: null, end: null },
          ],
        },
        { start: 3, end: 4, words: [] },
        { start: null, end: null, words: [] },
      ]),
    ).toEqual([
      { start: 0, end: 1 },
      { start: 3, end: 4 },
    ]);
  });
});
