import { describe, expect, it } from "vitest";
import { categoryOf, score } from "./categories";

const action = (id: string, group = "timeline") =>
  ({ id, group }) as Parameters<typeof categoryOf>[0];

describe("catégories de la palette", () => {
  it("sépare les outils, le montage, l'animation et l'affichage dans la timeline", () => {
    expect(categoryOf(action("timeline.toolBlade"))).toBe("tools");
    expect(categoryOf(action("timeline.snapping"))).toBe("tools");
    expect(categoryOf(action("timeline.cut"))).toBe("editing");
    expect(categoryOf(action("timeline.fadeIn"))).toBe("animation");
    expect(categoryOf(action("timeline.zoomFit"))).toBe("view");
    expect(categoryOf(action("timeline.markIn"))).toBe("playback");
  });

  it("range l'export et les préférences à part du reste du menu Fichier", () => {
    expect(categoryOf(action("file.export", "file"))).toBe("export");
    expect(categoryOf(action("file.themeDark", "file"))).toBe("preferences");
    expect(categoryOf(action("file.save", "file"))).toBe("project");
  });
});

describe("pertinence de la recherche", () => {
  it("classe le début du libellé avant un début de mot, puis un simple contenu", () => {
    const start = score("coup", "Couper au curseur", "");
    const word = score("coup", "Clip : couper", "");
    const inside = score("oupe", "Couper au curseur", "");
    expect(start).toBe(0);
    expect(word).toBe(1);
    expect(inside).toBe(2);
  });

  it("ignore les accents et trouve via l'id en dernier recours", () => {
    expect(score("decoupe", "Découpe", "")).toBe(0);
    expect(score("blade", "Outil lame", "timeline.toolBlade")).toBe(3);
    expect(score("zzz", "Couper", "timeline.cut")).toBeNull();
  });
});
