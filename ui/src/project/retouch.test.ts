import { describe, expect, it } from "vitest";
import { clip, project, track } from "./fixtures.test-utils";
import { cutsOf, nearestCut, pipPlacement } from "./retouch";

function sequence() {
  const p = project([
    track("v1", "video", [clip("a", "m", 0, 2), clip("b", "m", 2, 3), clip("c", "m", 6, 2)]),
    track("a1", "audio", [clip("x", "m", 0, 4), clip("y", "m", 4, 2)]),
  ]);
  const seq = p.sequences[0];
  if (!seq) throw new Error("séquence");
  return seq;
}

describe("coupes et transition par défaut (V4)", () => {
  it("une coupe = deux clips collés ; un trou n'en est pas une", () => {
    const cuts = cutsOf(sequence()).map((c) => `${c.left.id}|${c.right.id}`);
    expect(cuts).toEqual(["a|b", "x|y"]);
  });

  it("la coupe la plus proche de la tête de lecture, vidéo d'abord", () => {
    // La coupe audio (4 s) est plus proche de 3,8 s, mais la vidéo passe en premier.
    expect(nearestCut(sequence(), 3.8)?.left.id).toBe("a");
  });
});

describe("incrustation en un clic", () => {
  it("le coin haut droit place le clip réduit à 4 % du bord", () => {
    const place = pipPlacement(
      "top_right",
      { width: 1920, height: 1080 },
      { width: 1920, height: 1080 },
    );
    expect(place.scale).toBeCloseTo(0.35);
    // Bord droit du clip à 1920/2 − 43,2 px du centre.
    expect(place.x + (1920 * 0.35) / 2).toBeCloseTo(960 - 43.2);
    expect(place.y - (1080 * 0.35) / 2).toBeCloseTo(-(540 - 43.2));
  });

  it("plein cadre remet l'échelle et la position", () => {
    expect(pipPlacement("full", { width: 100, height: 100 }, { width: 50, height: 50 })).toEqual({
      scale: 1,
      x: 0,
      y: 0,
    });
  });
});
