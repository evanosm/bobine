import { describe, expect, it } from "vitest";
import type { DirEntry, FileInfo, FileKind } from "../bindings";
import {
  DEFAULT_VIEW,
  filterEntries,
  matchesQuery,
  naturalCompare,
  neighbour,
  selectAfterClick,
  sortEntries,
} from "./sortFilter";

function file(name: string, extra: Partial<DirEntry> = {}): DirEntry {
  return {
    name,
    path: `/sfx/${name}`,
    is_dir: false,
    kind: "audio",
    size: 100,
    modified_ms: 0,
    added_ms: 0,
    ...extra,
  };
}

function folder(name: string): DirEntry {
  return { ...file(name), is_dir: true, kind: "other", size: 0 };
}

function info(path: string, duration_ms: number, kind: FileKind = "audio"): FileInfo {
  return {
    path,
    kind,
    readable: true,
    duration_ms,
    video_codec: "",
    width: 0,
    height: 0,
    fps_centi: 0,
    audio_codec: "pcm_s16le",
    sample_rate: 48000,
    channels: 2,
  };
}

const names = (list: DirEntry[]) => list.map((e) => e.name);
const noInfo = { infos: new Map<string, FileInfo>() };

describe("tri du panneau Fichiers", () => {
  it("range les noms dans l'ordre naturel, sfx 2 avant sfx 10", () => {
    const list = [file("sfx 10.wav"), file("sfx 2.wav"), file("Sfx 1.wav")];
    expect(names(sortEntries(list, DEFAULT_VIEW, noInfo))).toEqual([
      "Sfx 1.wav",
      "sfx 2.wav",
      "sfx 10.wav",
    ]);
    expect(naturalCompare("été", "Ete")).toBe(0);
  });

  it("garde les dossiers en tête, même en ordre décroissant", () => {
    const list = [file("a.wav"), folder("Zèbres"), file("b.wav"), folder("Ambiances")];
    const sorted = sortEntries(list, { sort: "name", descending: true }, noInfo);
    expect(names(sorted)).toEqual(["Zèbres", "Ambiances", "b.wav", "a.wav"]);
    const bySize = sortEntries(list, { sort: "size", descending: true }, noInfo);
    expect(names(bySize).slice(0, 2)).toEqual(["Ambiances", "Zèbres"]);
  });

  it("trie par taille, dates et genre dans les deux sens", () => {
    const list = [
      file("gros.wav", { size: 900, modified_ms: 1, added_ms: 30 }),
      file("petit.wav", { size: 10, modified_ms: 3, added_ms: 10 }),
      file("moyen.mp4", { size: 400, modified_ms: 2, added_ms: 20, kind: "video" }),
    ];
    expect(names(sortEntries(list, { sort: "size", descending: false }, noInfo))).toEqual([
      "petit.wav",
      "moyen.mp4",
      "gros.wav",
    ]);
    expect(names(sortEntries(list, { sort: "modified", descending: true }, noInfo))[0]).toBe(
      "petit.wav",
    );
    expect(names(sortEntries(list, { sort: "added", descending: false }, noInfo))[0]).toBe(
      "petit.wav",
    );
    expect(names(sortEntries(list, { sort: "kind", descending: false }, noInfo))[0]).toBe(
      "moyen.mp4",
    );
  });

  it("trie par durée et range les fichiers pas encore lus en dernier", () => {
    const list = [file("long.wav"), file("inconnu.wav"), file("court.wav")];
    const infos = new Map([
      ["/sfx/long.wav", info("/sfx/long.wav", 9000)],
      ["/sfx/court.wav", info("/sfx/court.wav", 400)],
    ]);
    expect(names(sortEntries(list, { sort: "duration", descending: false }, { infos }))).toEqual([
      "court.wav",
      "long.wav",
      "inconnu.wav",
    ]);
    expect(names(sortEntries(list, { sort: "duration", descending: true }, { infos }))).toEqual([
      "long.wav",
      "court.wav",
      "inconnu.wav",
    ]);
  });
});

describe("filtres du panneau Fichiers", () => {
  const list = [
    folder("Portes"),
    file("porte grince.wav"),
    file("porte claque.wav"),
    file("ambiance forêt.wav"),
    file("plan large.mp4", { kind: "video" }),
    file("logo.png", { kind: "image" }),
  ];
  const infos = new Map([
    ["/sfx/porte grince.wav", info("/sfx/porte grince.wav", 1500)],
    ["/sfx/porte claque.wav", info("/sfx/porte claque.wav", 600)],
    ["/sfx/ambiance forêt.wav", info("/sfx/ambiance forêt.wav", 60000)],
    ["/sfx/plan large.mp4", info("/sfx/plan large.mp4", 1000, "video")],
    ["/sfx/logo.png", info("/sfx/logo.png", 0, "image")],
  ]);
  const ctx = { infos, favorites: new Set<string>(), labels: {}, query: "" };

  it("combine genre et durée maximale, en gardant les dossiers", () => {
    const view = { ...DEFAULT_VIEW, kinds: ["audio" as const], max_duration_ms: 2000 };
    expect(names(filterEntries(list, view, ctx))).toEqual([
      "Portes",
      "porte grince.wav",
      "porte claque.wav",
    ]);
  });

  it("écarte une image et un fichier pas encore lu du filtre de durée", () => {
    const view = { ...DEFAULT_VIEW, max_duration_ms: 2000 };
    const withUnknown = [...list, file("pas lu.wav")];
    const shown = names(filterEntries(withUnknown, view, ctx));
    expect(shown).not.toContain("logo.png");
    expect(shown).not.toContain("pas lu.wav");
    expect(shown).toContain("plan large.mp4");
  });

  it("cherche sans casse ni accents, mot par mot, en plus des autres filtres", () => {
    const view = { ...DEFAULT_VIEW, kinds: ["audio" as const] };
    expect(names(filterEntries(list, view, { ...ctx, query: "FORET" }))).toEqual([
      "ambiance forêt.wav",
    ]);
    expect(names(filterEntries(list, view, { ...ctx, query: "claque porte" }))).toEqual([
      "porte claque.wav",
    ]);
    expect(matchesQuery("Été 2024", "ete")).toBe(true);
  });

  it("filtre les favoris et une étiquette, dossiers compris", () => {
    const marked = {
      ...ctx,
      favorites: new Set(["/sfx/porte grince.wav", "/sfx/plan large.mp4"]),
      labels: { "/sfx/porte grince.wav": "red", "/sfx/Portes": "red" },
    };
    expect(names(filterEntries(list, { ...DEFAULT_VIEW, favorites_only: true }, marked))).toEqual([
      "porte grince.wav",
      "plan large.mp4",
    ]);
    expect(names(filterEntries(list, { ...DEFAULT_VIEW, label: "red" }, marked))).toEqual([
      "Portes",
      "porte grince.wav",
    ]);
    const both = { ...DEFAULT_VIEW, favorites_only: true, label: "red", kinds: ["audio" as const] };
    expect(names(filterEntries(list, both, marked))).toEqual(["porte grince.wav"]);
  });
});

describe("sélection au clavier et à la souris", () => {
  const order = ["a", "b", "c", "d"];

  it("remplace, ajoute ou retire, et prend une plage depuis l'ancre", () => {
    expect(selectAfterClick(order, ["a"], "a", "c", "single")).toEqual(["c"]);
    expect(selectAfterClick(order, ["a"], "a", "c", "toggle")).toEqual(["a", "c"]);
    expect(selectAfterClick(order, ["a", "c"], "a", "c", "toggle")).toEqual(["a"]);
    expect(selectAfterClick(order, ["d"], "d", "b", "range")).toEqual(["b", "c", "d"]);
    // Sans ancre, Maj + clic sélectionne le seul élément cliqué.
    expect(selectAfterClick(order, [], null, "b", "range")).toEqual(["b"]);
  });

  it("passe au voisin avec les flèches sans sortir de la liste", () => {
    expect(neighbour(order, "b", 1)).toBe("c");
    expect(neighbour(order, "d", 1)).toBe("d");
    expect(neighbour(order, "a", -1)).toBe("a");
    expect(neighbour(order, null, 1)).toBe("a");
    expect(neighbour(order, null, -1)).toBe("d");
    expect(neighbour([], "a", 1)).toBeNull();
  });
});
