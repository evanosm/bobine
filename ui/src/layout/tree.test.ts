import { describe, expect, it } from "vitest";
import {
  addPanel,
  cleanup,
  defaultLayout,
  dockPanel,
  findTabsWithPanel,
  type LayoutNode,
  movePanel,
  panelsIn,
  removePanel,
  repairLayout,
  resizeSplit,
  showsTabBar,
  split,
  tabs,
} from "./tree";

const KNOWN = [
  "media",
  "viewer",
  "inspector",
  "timeline",
  "history",
  "stats",
  "transcript",
  "export",
];

/** Layout complet du M3 (tous les panneaux), base des tests de manipulation de l'arbre. */
function fullLayout(): LayoutNode {
  return split(
    "root",
    "column",
    [
      split(
        "top",
        "row",
        [
          tabs("left", ["media"]),
          tabs("center", ["viewer"]),
          tabs("right", ["inspector", "transcript", "history", "stats"], "inspector"),
        ],
        [0.22, 0.53, 0.25],
      ),
      tabs("bottom", ["timeline"]),
    ],
    [0.6, 0.4],
  );
}

describe("layout des panneaux", () => {
  it("le layout Montage par défaut ne contient que le viewer et la timeline", () => {
    expect(panelsIn(defaultLayout())).toEqual(["viewer", "timeline"]);
  });

  it("ancrer un panneau ajoute une colonne latérale, puis des onglets dans cette colonne", () => {
    const once = dockPanel(defaultLayout(), "media");
    expect(findTabsWithPanel(once, "media")?.id).toBe("side");
    const twice = dockPanel(once, "history");
    expect(findTabsWithPanel(twice, "history")?.panels).toEqual(["media", "history"]);
    expect(dockPanel(twice, "viewer")).toEqual(twice);
  });

  it("un layout survit à un aller-retour JSON à l'identique", () => {
    const moved = movePanel(fullLayout(), "history", "left", "bottom");
    const restored = repairLayout(JSON.parse(JSON.stringify(moved)), KNOWN);
    expect(restored).toEqual(moved);
  });

  it("un fichier corrompu donne le layout par défaut", () => {
    expect(repairLayout("pas du json", KNOWN)).toEqual(defaultLayout());
    expect(repairLayout({ type: "split", children: "?" }, KNOWN)).toEqual(defaultLayout());
    expect(repairLayout(null, KNOWN)).toEqual(defaultLayout());
  });

  it("les panneaux inconnus sont ignorés", () => {
    const raw = {
      type: "tabs",
      id: "t",
      panels: ["viewer", "plugin-inconnu", "timeline"],
      active: "plugin-inconnu",
    };
    const repaired = repairLayout(raw, KNOWN);
    expect(panelsIn(repaired)).toEqual(["viewer", "timeline"]);
    expect(repaired.type === "tabs" && repaired.active).toBe("viewer");
  });

  it("le viewer et la timeline sont toujours présents après réparation", () => {
    const repaired = repairLayout(
      { type: "tabs", id: "t", panels: ["media"], active: "media" },
      KNOWN,
    );
    expect(panelsIn(repaired)).toContain("viewer");
    expect(panelsIn(repaired)).toContain("timeline");
  });

  it("un panneau en double n'apparaît qu'une fois", () => {
    const raw = split(
      "s",
      "row",
      [tabs("a", ["viewer", "media"]), tabs("b", ["media", "timeline"])],
      [0.5, 0.5],
    );
    expect(panelsIn(repairLayout(raw, KNOWN))).toEqual(["viewer", "media", "timeline"]);
  });

  it("garde plusieurs panneaux d'accès rapide, chacun une fois, et rejette un id mal formé", () => {
    const raw = split(
      "s",
      "row",
      [
        tabs("a", ["viewer", "browser:qa1", "browser:qa2"]),
        tabs("b", ["browser:qa1", "browser:../../etc", "timeline"]),
      ],
      [0.5, 0.5],
    );
    expect(panelsIn(repairLayout(raw, KNOWN))).toEqual([
      "viewer",
      "browser:qa1",
      "browser:qa2",
      "timeline",
    ]);
  });

  it("ancre et ferme un panneau d'accès rapide comme un autre", () => {
    const docked = dockPanel(defaultLayout(), "browser:qa1");
    expect(panelsIn(docked)).toContain("browser:qa1");
    const again = dockPanel(dockPanel(docked, "browser:qa2"), "browser:qa1");
    expect(panelsIn(again).filter((p) => p.startsWith("browser:"))).toEqual([
      "browser:qa1",
      "browser:qa2",
    ]);
    const closed = removePanel(again, "browser:qa1");
    expect(closed && panelsIn(closed)).toEqual(["viewer", "timeline", "browser:qa2"]);
  });

  it("fermer le dernier onglet d'un groupe retire le groupe et resserre la séparation", () => {
    const closed = removePanel(fullLayout(), "media");
    expect(closed && panelsIn(closed)).not.toContain("media");
    const top = closed?.type === "split" ? closed.children[0] : null;
    expect(top?.type === "split" && top.children.length).toBe(2);
  });

  it("rouvrir un panneau l'ajoute en onglet actif", () => {
    const closed = removePanel(fullLayout(), "history");
    const reopened = addPanel(closed, "history");
    const group = findTabsWithPanel(reopened, "history");
    expect(group?.active).toBe("history");
  });

  it("déposer un panneau au centre d'un groupe en fait un onglet", () => {
    const moved = movePanel(fullLayout(), "media", "bottom", "center");
    expect(findTabsWithPanel(moved, "media")?.id).toBe("bottom");
  });

  it("déposer un panneau sur un bord coupe le groupe en deux", () => {
    const moved = movePanel(fullLayout(), "history", "center", "left");
    const group = findTabsWithPanel(moved, "history");
    expect(group?.panels).toEqual(["history"]);
    expect(findTabsWithPanel(moved, "viewer")?.panels).toEqual(["viewer"]);
  });

  it("déposer le seul onglet d'un groupe sur lui-même ne change rien", () => {
    const layout = fullLayout();
    expect(movePanel(layout, "viewer", "center", "left")).toBe(layout);
  });

  it("les tailles redimensionnées restent des parts positives qui somment à 1", () => {
    const resized = resizeSplit(fullLayout(), "top", [0.5, -1, 0.5]);
    const top = resized.type === "split" ? resized.children[0] : null;
    const sizes = top?.type === "split" ? top.sizes : [];
    expect(sizes.every((s) => s > 0)).toBe(true);
    expect(sizes.reduce((a, b) => a + b, 0)).toBeCloseTo(1);
  });

  it("une séparation à un seul enfant est remplacée par cet enfant", () => {
    const node: LayoutNode = split("s", "row", [tabs("a", ["viewer"]), tabs("b", [])], [0.5, 0.5]);
    expect(cleanup(node)).toEqual(tabs("a", ["viewer"]));
  });

  it("le viewer et la timeline seuls n'ont pas de barre d'onglets, sauf en personnalisation", () => {
    expect(showsTabBar(["viewer"], false)).toBe(false);
    expect(showsTabBar(["timeline"], false)).toBe(false);
    expect(showsTabBar(["viewer"], true)).toBe(true);
    expect(showsTabBar(["media"], false)).toBe(true);
    expect(showsTabBar(["viewer", "media"], false)).toBe(true);
  });
});
