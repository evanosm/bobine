import { describe, expect, it } from "vitest";
import type { MediaAsset, Project } from "../../bindings";
import {
  filterMedia,
  fullyRejected,
  groupByFolder,
  hasFilters,
  menuFilterCount,
  NO_FILTERS,
  orientationOf,
  rangeIds,
  sortMedia,
  usedMediaIds,
} from "./mediaList";

function asset(
  id: string,
  path: string,
  duration: number,
  kind: "video" | "audio" | "image" = "video",
  size: [number, number] = [1920, 1080],
) {
  return {
    id,
    path,
    fingerprint: "fp",
    ranges: [],
    info: {
      kind,
      duration,
      width: size[0],
      height: size[1],
      fps: { num: 30, den: 1 },
      audio_streams: 1,
    },
  } as unknown as MediaAsset;
}

const items = [
  asset("a", "/x/plan 10.mp4", 5),
  asset("b", "/x/plan 2.mp4", 20),
  asset("c", "/x/musique.wav", 10, "audio"),
];
const ids = (list: readonly MediaAsset[]) => list.map((m) => m.id);

describe("tri des médias", () => {
  it("garde l'ordre d'import par défaut, et le retourne en sens inverse", () => {
    expect(ids(sortMedia(items, "added"))).toEqual(["a", "b", "c"]);
    expect(ids(sortMedia(items, "added", { descending: true }))).toEqual(["c", "b", "a"]);
  });

  it("trie les noms dans l'ordre naturel (plan 2 avant plan 10)", () => {
    expect(ids(sortMedia(items, "name"))).toEqual(["c", "b", "a"]);
    expect(ids(sortMedia(items, "name", { descending: true }))).toEqual(["a", "b", "c"]);
  });

  it("met les médias les plus longs en premier, sauf si on demande l'ordre croissant", () => {
    expect(ids(sortMedia(items, "duration"))).toEqual(["b", "c", "a"]);
    expect(ids(sortMedia(items, "duration", { descending: false }))).toEqual(["a", "c", "b"]);
  });

  it("regroupe par type puis départage par nom naturel", () => {
    expect(ids(sortMedia(items, "kind"))).toEqual(["b", "a", "c"]);
  });

  it("met les plus grandes images en premier, les sons sans image toujours à la fin", () => {
    const list = [
      asset("hd", "/x/hd.mp4", 1, "video", [1280, 720]),
      asset("son", "/x/son.wav", 1, "audio"),
      asset("4k", "/x/4k.mp4", 1, "video", [3840, 2160]),
    ];
    expect(ids(sortMedia(list, "resolution"))).toEqual(["4k", "hd", "son"]);
    expect(ids(sortMedia(list, "resolution", { descending: false }))).toEqual(["hd", "4k", "son"]);
  });

  it("trie par date du fichier, les plus récents d'abord, à date égale par nom", () => {
    const dates = new Map([
      ["a", 100],
      ["b", 300],
      ["c", 100],
    ]);
    expect(ids(sortMedia(items, "date", { dates }))).toEqual(["b", "c", "a"]);
    expect(ids(sortMedia(items, "date", { dates, descending: false }))).toEqual(["c", "a", "b"]);
  });

  it("laisse à la fin un média dont la date n'est pas connue", () => {
    const dates = new Map([["c", 5]]);
    expect(ids(sortMedia(items, "date", { dates }))).toEqual(["c", "b", "a"]);
  });
});

describe("filtres des médias", () => {
  const library = [
    asset("large", "/x/large.mp4", 5),
    asset("haut", "/x/haut.mp4", 5, "video", [1080, 1920]),
    asset("carre", "/x/carre.jpg", 0, "image", [1080, 1080]),
    asset("son", "/x/son.wav", 5, "audio"),
  ];

  it("reconnaît l'orientation, avec un peu de marge pour le carré", () => {
    expect(library.map(orientationOf)).toEqual(["landscape", "portrait", "square", null]);
    expect(orientationOf(asset("p", "/p.jpg", 0, "image", [1000, 1015]))).toBe("square");
  });

  it("ne filtre rien par défaut", () => {
    expect(hasFilters(NO_FILTERS)).toBe(false);
    expect(ids(filterMedia(library, NO_FILTERS, new Set()))).toEqual(ids(library));
  });

  it("garde seulement le type choisi", () => {
    expect(ids(filterMedia(library, { ...NO_FILTERS, kind: "audio" }, new Set()))).toEqual(["son"]);
  });

  it("cumule type, orientation et médias pas encore utilisés", () => {
    const filters = { ...NO_FILTERS, orientation: "portrait" as const, unused: true };
    expect(hasFilters(filters)).toBe(true);
    expect(ids(filterMedia(library, filters, new Set()))).toEqual(["haut"]);
    expect(ids(filterMedia(library, filters, new Set(["haut"])))).toEqual([]);
  });

  it("garde les favoris et masque les médias entièrement rejetés", () => {
    const fav = {
      ...library[0],
      ranges: [{ id: "f", kind: "favorite", start: 0, end: 1, label: null }],
    } as unknown as MediaAsset;
    const rejected = {
      ...library[1],
      ranges: [{ id: "r", kind: "rejected", start: 0, end: 5, label: null }],
    } as unknown as MediaAsset;
    const list = [fav, rejected, library[3] as MediaAsset];
    expect(ids(filterMedia(list, { ...NO_FILTERS, favorites: true }, new Set()))).toEqual([
      "large",
    ]);
    expect(ids(filterMedia(list, { ...NO_FILTERS, hideRejected: true }, new Set()))).toEqual([
      "large",
      "son",
    ]);
  });

  it("garde les médias qui ont des moments à voir (dérush)", () => {
    const toReview = {
      ...library[0],
      ranges: [{ id: "v", kind: "maybe", start: 0, end: 1, label: "" }],
    } as unknown as MediaAsset;
    const list = [toReview, library[3] as MediaAsset];
    expect(ids(filterMedia(list, { ...NO_FILTERS, maybe: true }, new Set()))).toEqual(["large"]);
    expect(menuFilterCount({ ...NO_FILTERS, maybe: true })).toBe(1);
  });

  it("trouve les médias posés dans toutes les séquences, pas les textes", () => {
    const project = {
      sequences: [
        {
          tracks: [
            { clips: [{ source: { type: "media", id: "a" } }, { source: { type: "text" } }] },
          ],
        },
        { tracks: [{ clips: [{ source: { type: "media", id: "b" } }] }] },
      ],
    } as unknown as Project;
    expect([...usedMediaIds(project)].sort()).toEqual(["a", "b"]);
    expect(usedMediaIds(null).size).toBe(0);
  });
});

describe("regroupement par dossier", () => {
  const labels = (groups: ReturnType<typeof groupByFolder>) =>
    groups.map((g) => `${g.label}:${ids(g.items).join(",")}`);

  it("nomme les sous-dossiers d'un dossier importé par rapport à lui", () => {
    const all = [
      asset("a", "/V/Vacances/a.mp4", 1),
      asset("b", "/V/Vacances/Jour 2/b.mp4", 1),
      asset("c", "/V/Vacances/Jour 10/Sons/c.wav", 1, "audio"),
      asset("d", "/V/Vacances/Jour 2/d.mp4", 1),
    ];
    expect(labels(groupByFolder(all, all))).toEqual([
      "Vacances:a",
      "Jour 2:b,d",
      "Jour 10 / Sons:c",
    ]);
  });

  it("met la racine de l'import en premier, puis chaque dossier avant ses sous-dossiers", () => {
    const all = [
      asset("r", "/V/Tournage/r.mp4", 1),
      asset("a", "/V/Tournage/Sons/Ambiances/a.wav", 1, "audio"),
      asset("s", "/V/Tournage/Sons/s.wav", 1, "audio"),
      asset("z", "/V/Tournage/Sons B/z.wav", 1, "audio"),
      asset("i", "/V/Tournage/Interview/i.mp4", 1),
    ];
    expect(labels(groupByFolder(all, all))).toEqual([
      "Tournage:r",
      "Interview:i",
      "Sons:s",
      "Sons / Ambiances:a",
      "Sons B:z",
    ]);
  });

  it("compte les filtres rangés dans le menu, sans le type", () => {
    expect(menuFilterCount({ ...NO_FILTERS, kind: "video" })).toBe(0);
    expect(
      menuFilterCount({ ...NO_FILTERS, orientation: "square", unused: true, hideRejected: true }),
    ).toBe(3);
  });

  it("nomme des dossiers frères importés ensemble sans leur parent commun", () => {
    const all = [
      asset("a", "/V/Tournage/Jour 1/a.mp4", 1),
      asset("b", "/V/Tournage/Jour 2/b.mp4", 1),
    ];
    expect(labels(groupByFolder(all, all))).toEqual(["Jour 1:a", "Jour 2:b"]);
  });

  it("donne le nom du dossier parent à un import isolé, chemins Windows compris", () => {
    const all = [
      asset("a", "/V/Tournage/Jour 1/a.mp4", 1),
      asset("w", "C:\\Users\\Léa\\Musique\\w.mp3", 1, "audio"),
    ];
    expect(labels(groupByFolder(all, all))).toEqual(["Jour 1:a", "Musique:w"]);
  });

  it("garde l'ordre des médias reçus dans chaque groupe et ne montre que ceux-là", () => {
    const all = [asset("a", "/x/a.mp4", 1), asset("b", "/x/b.mp4", 1), asset("c", "/y/c.mp4", 1)];
    const shown = [all[1], all[0]] as MediaAsset[];
    const groups = groupByFolder(shown, all);
    expect(groups).toHaveLength(1);
    expect(groups[0]?.items.map((m) => m.id)).toEqual(["b", "a"]);
  });
});

describe("sélection par plage", () => {
  const order = ["a", "b", "c", "d"];

  it("sélectionne tout entre l'ancre et le média cliqué, dans les deux sens", () => {
    expect(rangeIds(order, "b", "d")).toEqual(["b", "c", "d"]);
    expect(rangeIds(order, "d", "b")).toEqual(["b", "c", "d"]);
  });

  it("sans ancre, ne sélectionne que le média cliqué", () => {
    expect(rangeIds(order, null, "c")).toEqual(["c"]);
  });
});

describe("médias rejetés", () => {
  it("reconnaît un média entièrement rejeté", () => {
    const rejected = {
      ...items[0],
      ranges: [{ id: "r", kind: "rejected", start: 0, end: 5, label: null }],
    } as unknown as MediaAsset;
    expect(fullyRejected(rejected)).toBe(true);
    expect(fullyRejected(items[1] as MediaAsset)).toBe(false);
  });
});
