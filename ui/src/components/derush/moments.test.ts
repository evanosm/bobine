import { describe, expect, it } from "vitest";
import type { MediaAsset, MediaRange } from "../../bindings";
import {
  chooseVariantCommands,
  countStates,
  filterRushes,
  fold,
  groupMoments,
  momentKey,
  NO_MOMENT_FILTER,
  onCurrentMedia,
  rushMoments,
  stateCommands,
  withRangeCommands,
} from "./moments";

const range = (
  id: string,
  kind: MediaRange["kind"],
  start: number,
  extra: Partial<MediaRange> = {},
): MediaRange => ({ id, kind, start, end: start + 10, label: "", by_ai: true, ...extra });

const asset = (id: string, ranges: MediaRange[]): MediaAsset =>
  ({ id, path: `/rushes/${id}.mp4`, ranges }) as unknown as MediaAsset;

const key = (
  k: string,
  mods: Partial<{ metaKey: boolean; ctrlKey: boolean; altKey: boolean }> = {},
) => momentKey({ key: k, metaKey: false, ctrlKey: false, altKey: false, ...mods });

describe("moments du dérush", () => {
  it("regroupe les variantes et met en avant la gardée, puis l'à voir", () => {
    const groups = groupMoments("m", [
      range("b", "rejected", 30, { group: "g1" }),
      range("a", "favorite", 20, { group: "g1" }),
      range("c", "maybe", 50, { group: "g2" }),
      range("d", "rejected", 40, { group: "g2" }),
      range("solo", "rejected", 0),
    ]);
    expect(groups.map((g) => g.chosen.id)).toEqual(["solo", "a", "c"]);
    expect(groups[1]?.variants.map((v) => v.id)).toEqual(["b"]);
    expect(groups[2]?.variants.map((v) => v.id)).toEqual(["d"]);
  });

  it("ignore les points d'entrée et de sortie", () => {
    expect(groupMoments("m", [range("io", "marked", 0)])).toEqual([]);
    expect(rushMoments([asset("vide", [range("io", "marked", 0)])])).toEqual([]);
  });

  it("filtre par état, par origine et par texte sans accents", () => {
    const rushes = rushMoments([
      asset("m", [
        range("a", "favorite", 0, { label: "Réaction au prix" }),
        range("b", "rejected", 20, { label: "Plan flou" }),
        range("c", "maybe", 40, { label: "Rires", by_ai: false }),
      ]),
    ]);
    const ids = (f: Partial<typeof NO_MOMENT_FILTER>) =>
      filterRushes(rushes, { ...NO_MOMENT_FILTER, ...f }, (a) => a.path)
        .flatMap((r) => r.groups)
        .map((g) => g.chosen.id);
    expect(ids({ state: "rejected" })).toEqual(["b"]);
    expect(ids({ origin: "manual" })).toEqual(["c"]);
    expect(ids({ origin: "ai" })).toEqual(["a", "b"]);
    expect(ids({ query: "reaction" })).toEqual(["a"]);
    expect(ids({ query: "rushes/m" })).toEqual(["a", "b", "c"]);
    expect(countStates(rushes)).toEqual({ favorite: 1, maybe: 1, rejected: 1 });
  });

  it("change l'état d'un moment en gardant sa plage, sa raison, son groupe et son origine", () => {
    const [group] = groupMoments("m", [range("a", "maybe", 5, { label: "Rires", group: "g" })]);
    if (!group) throw new Error("groupe attendu");
    expect(stateCommands(group, "maybe")).toEqual([]);
    expect(stateCommands(group, "favorite")).toEqual([
      {
        type: "SetMediaRange",
        media: "m",
        id: "a",
        kind: "favorite",
        start: 5,
        end: 15,
        label: "Rires",
        group: "g",
        by_ai: true,
      },
    ]);
  });

  it("choisit une autre variante en une transaction : elle passe gardée, l'ancienne écartée", () => {
    const [group] = groupMoments("m", [
      range("a", "maybe", 0, { group: "g", label: "Meilleure prise" }),
      range("b", "rejected", 30, { group: "g", label: "Autre prise" }),
    ]);
    if (!group) throw new Error("groupe attendu");
    const list = chooseVariantCommands(group, "b");
    expect(list).toMatchObject([
      { type: "SetMediaRange", id: "b", kind: "favorite", label: "Meilleure prise", group: "g" },
      { type: "SetMediaRange", id: "a", kind: "rejected", label: "Autre prise", group: "g" },
    ]);
    expect(chooseVariantCommands(group, "inconnue")).toEqual([]);
  });

  it("montre en aperçu les plages d'une proposition sans rien écrire", () => {
    const before = [asset("m", [range("old", "favorite", 0), range("hand", "rejected", 90)])];
    const after = withRangeCommands(before, [
      { type: "RemoveMediaRange", media: "m", id: "old" },
      {
        type: "SetMediaRange",
        media: "m",
        id: "new",
        kind: "maybe",
        start: 3,
        end: 8,
        label: "Rires",
        group: null,
        by_ai: true,
      },
    ]);
    expect((after[0]?.ranges ?? []).map((r) => [r.id, r.kind])).toEqual([
      ["hand", "rejected"],
      ["new", "maybe"],
    ]);
    expect((before[0]?.ranges ?? []).map((r) => r.id)).toEqual(["old", "hand"]);
  });

  it("garde G, V, X, flèches et Entrée pour la liste, laisse les combinaisons à l'app", () => {
    expect(key("g")).toBe("favorite");
    expect(key("G")).toBe("favorite");
    expect(key("v")).toBe("maybe");
    expect(key("x")).toBe("rejected");
    expect(key("ArrowDown")).toBe("next");
    expect(key("ArrowUp")).toBe("previous");
    expect(key("Enter")).toBe("play");
    expect(key("x", { metaKey: true })).toBeNull();
    expect(key("v", { ctrlKey: true })).toBeNull();
    expect(key("a")).toBeNull();
  });

  it("compare les textes sans accents ni majuscules", () => {
    expect(fold("Écarté À VOIR")).toBe("ecarte a voir");
  });
});

describe("dérush appliqué sur le projet actuel", () => {
  it("laisse les commandes d'un média retiré et ne retire pas une plage déjà partie", () => {
    const now = [asset("m", [range("gardee", "favorite", 0)])];
    const list = onCurrentMedia(now, [
      { type: "RemoveMediaRange", media: "m", id: "gardee" },
      { type: "RemoveMediaRange", media: "m", id: "deja-partie" },
      { type: "SetMediaRange", media: "m", id: "n1", kind: "maybe", start: 0, end: 10 },
      { type: "SetMediaRange", media: "retire", id: "n2", kind: "favorite", start: 0, end: 10 },
    ] as Parameters<typeof onCurrentMedia>[1]);
    expect(list.map((c) => ("id" in c ? c.id : ""))).toEqual(["gardee", "n1"]);
  });
});
