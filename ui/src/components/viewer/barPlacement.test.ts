import { describe, expect, it } from "vitest";
import type { Clip, Sequence } from "../../bindings";
import { clip, project, s, track } from "../../project/fixtures.test-utils";
import {
  MINI_BAR_GAP,
  miniBarClip,
  miniBarItems,
  miniBarPlace,
  rotateHandleBelow,
  workSurface,
} from "./barPlacement";

function sequenceWith(video: Clip[], audio: Clip[] = []): Sequence {
  const seq = project([track("v1", "video", video), track("a1", "audio", audio)]).sequences[0];
  if (!seq) throw new Error("fixture");
  return seq;
}

const textClip = (id: string): Clip =>
  ({ ...clip(id, "m", 0, 4), source: { type: "text" } }) as unknown as Clip;

describe("calque qui porte la mini-barre", () => {
  it("le seul clip image choisi, à l'image sous la tête de lecture", () => {
    const v = clip("v", "m", 0, 4);
    const sequence = sequenceWith([v], [clip("a", "m", 0, 4)]);
    // Vidéo et son liés choisis ensemble : la barre va sur la vidéo.
    expect(miniBarClip(sequence, ["v", "a"], s(1))?.id).toBe("v");
    // Tête de lecture hors du clip : pas de barre.
    expect(miniBarClip(sequence, ["v"], s(5))).toBeNull();
  });

  it("aucune barre pour plusieurs calques, un son seul ou un clip désactivé", () => {
    const sequence = sequenceWith(
      [clip("v", "m", 0, 2), clip("w", "m", 2, 2)],
      [clip("a", "m", 0, 4)],
    );
    expect(miniBarClip(sequence, ["v", "w"], s(1))).toBeNull();
    expect(miniBarClip(sequence, ["a"], s(1))).toBeNull();
    const off = sequenceWith([{ ...clip("v", "m", 0, 4), enabled: false }]);
    expect(miniBarClip(off, ["v"], s(1))).toBeNull();
  });
});

describe("actions de la mini-barre", () => {
  it("un texte : Style, Animer, puis Demander à Bob s'il existe", () => {
    expect(miniBarItems(textClip("t"), false, true)).toEqual(["style", "animate", "ask"]);
    expect(miniBarItems(textClip("t"), false, false)).toEqual(["style", "animate"]);
  });

  it("une vidéo : Scinder, Vitesse, Fondu ; une image fixe n'a pas de vitesse", () => {
    expect(miniBarItems(clip("v", "m", 0, 4), false, true)).toEqual(["cut", "speed", "fade"]);
    expect(miniBarItems(clip("i", "m", 0, 4), true, true)).toEqual(["cut", "animate", "fade"]);
  });

  it("jamais plus de trois actions, quelle que soit la nature du calque", () => {
    for (const type of ["text", "shape", "media", "group", "camera", "adjustment", "null"]) {
      const c = { ...clip("c", "m", 0, 4), source: { type } } as unknown as Clip;
      expect(miniBarItems(c, false, true).length).toBeLessThanOrEqual(3);
    }
  });
});

describe("place de la mini-barre", () => {
  const image = { x: 0, y: 0, width: 800, height: 450 };
  const bar = { width: 200, height: 38 };

  it("centrée 12 px au-dessus du calque", () => {
    const place = miniBarPlace({ x: 300, y: 200, width: 200, height: 50 }, image, bar);
    expect(place).toMatchObject({ x: 300, y: 200 - MINI_BAR_GAP - 38, side: "above" });
  });

  it("sous le calque quand il touche le haut de l'image, et jamais hors de l'image", () => {
    const place = miniBarPlace({ x: -100, y: 10, width: 200, height: 50 }, image, bar);
    expect(place.side).toBe("below");
    expect(place.y).toBe(10 + 50 + MINI_BAR_GAP);
    expect(place.x).toBe(8);
    const right = miniBarPlace({ x: 750, y: 200, width: 200, height: 50 }, image, bar);
    expect(right.x + right.width).toBeLessThanOrEqual(image.width - 8);
  });

  it("calque qui remplit l'image : la barre se pose en haut de l'image", () => {
    const place = miniBarPlace(image, image, bar);
    expect(place.y).toBe(8);
  });

  it("la toile entière borne la barre, hors barre de lecture", () => {
    expect(workSurface({ width: 800, height: 450 })).toEqual({
      x: 0,
      y: 0,
      width: 800,
      height: 394,
    });
  });

  it("calque hors du cadre : la barre le suit sur la toile", () => {
    const frame = { x: 100, y: 60, width: 600, height: 300 };
    const outside = { x: 20, y: 120, width: 120, height: 40 };
    const place = miniBarPlace(outside, workSurface({ width: 800, height: 450 }), bar);
    expect(place.x).toBeLessThan(frame.x);
    expect(place.y).toBeCloseTo(outside.y - 12 - bar.height);
  });
});

describe("poignée de rotation et mini-barre", () => {
  const viewer = { width: 800, height: 450 };
  const box = { cx: 400, cy: 225, width: 200, height: 50, rotation: 0 };

  it("passe sous le calque quand la barre est au-dessus", () => {
    const bar = miniBarPlace(
      { x: 300, y: 200, width: 200, height: 50 },
      { x: 0, y: 0, ...viewer },
      {
        width: 200,
        height: 38,
      },
    );
    expect(rotateHandleBelow(box, viewer, bar, 22)).toBe(true);
  });

  it("reste au-dessus sans barre", () => {
    expect(rotateHandleBelow(box, viewer, null, 22)).toBe(false);
  });
});
