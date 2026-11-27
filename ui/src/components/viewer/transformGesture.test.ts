import { describe, expect, it } from "vitest";
import type { Clip } from "../../bindings";
import { clip, s } from "../../project/fixtures.test-utils";
import { boxPoint, croppedBox, type OrientedBox } from "../ai/pick/viewerPick";
import {
  angleStep,
  cropFromHandle,
  moveAnchor,
  pastDragThreshold,
  pivotPoint,
  scaleFromHandle,
  shownMotion,
  snapMove,
  snapTargetsOf,
} from "./transformGesture";

// Un calque de 200 × 100 px à l'écran, centré en (500, 300), 1 px d'écran = 1 px de séquence.
const box: OrientedBox = { cx: 500, cy: 300, width: 200, height: 100, rotation: 0 };
const base = {
  box,
  scale: 1,
  position: { x: 0, y: 0 },
  anchor: { x: 0, y: 0 },
  fit: 1,
  toScreen: 1,
};

describe("redimensionner depuis une poignée", () => {
  it("garde le coin opposé en place", () => {
    // On tire le coin bas-droit de 100 px vers la droite et 50 vers le bas : échelle × 1,5.
    const r = scaleFromHandle({
      ...base,
      handle: "se",
      symmetric: false,
      pointer: { x: 700, y: 400 },
    });
    expect(r.scale).toBeCloseTo(1.5);
    // Le centre recule de la moitié de l'agrandissement : le coin haut-gauche reste en (400, 250).
    expect(r.position).toEqual({ x: 50, y: 25 });
  });

  it("avec Alt / Option, grandit des deux côtés autour du centre", () => {
    const r = scaleFromHandle({
      ...base,
      handle: "se",
      symmetric: true,
      pointer: { x: 650, y: 375 },
    });
    expect(r.scale).toBeCloseTo(1.5);
    expect(r.position).toEqual({ x: 0, y: 0 });
  });

  it("suit la rotation du calque", () => {
    const turned = { ...box, rotation: 90 };
    const grip = boxPoint(turned, 1, 1);
    const pivot = boxPoint(turned, 0, 0);
    // Pointeur deux fois plus loin du pivot que la poignée, sur le même axe.
    const pointer = { x: pivot.x + 2 * (grip.x - pivot.x), y: pivot.y + 2 * (grip.y - pivot.y) };
    const r = scaleFromHandle({ ...base, box: turned, handle: "se", symmetric: false, pointer });
    expect(r.scale).toBeCloseTo(2);
  });
});

describe("recadrer depuis une poignée (Cmd / Ctrl)", () => {
  it("un coin recadre ses deux bords", () => {
    const crop = cropFromHandle(
      box,
      "nw",
      { x: 420, y: 270 },
      { left: 0, top: 0, right: 0, bottom: 0, radius: 0 },
    );
    expect(crop.left).toBeCloseTo(0.1);
    expect(crop.top).toBeCloseTo(0.2);
    expect(crop.right).toBe(0);
  });

  it("dans le repère du calque tourné", () => {
    const turned = { ...box, rotation: 180 };
    // Tourné d'un demi-tour, le bord gauche du calque est à droite à l'écran.
    const crop = cropFromHandle(
      turned,
      "w",
      { x: 580, y: 300 },
      { left: 0, top: 0, right: 0, bottom: 0, radius: 0 },
    );
    expect(crop.left).toBeCloseTo(0.1);
  });
});

describe("magnétisme du viewer", () => {
  const frame = { x: 0, y: 0, width: 1000, height: 600 };

  it("colle le centre du calque au centre du cadre", () => {
    const r = snapMove({ x: 396, y: 248, width: 200, height: 100 }, snapTargetsOf([frame]));
    expect(r.dx).toBe(4);
    expect(r.dy).toBe(2);
    expect(r.guideX).toBe(500);
  });

  it("ne colle pas au-delà de quelques pixels", () => {
    const r = snapMove({ x: 380, y: 100, width: 200, height: 100 }, snapTargetsOf([frame]));
    expect(r).toEqual({ dx: 0, dy: 0, guideX: null, guideY: null });
  });
});

describe("calque recadré", () => {
  const crop = { left: 0.25, top: 0, right: 0, bottom: 0.5, radius: 0 };

  it("le rectangle affiché est la partie visible", () => {
    const visible = croppedBox(box, crop);
    expect(visible).toMatchObject({ cx: 525, cy: 275, width: 150, height: 50 });
  });

  it("le recadrage ne s'étend pas au-delà de l'image d'origine", () => {
    // On tire le bord gauche bien au-delà du bord de la vidéo.
    const next = cropFromHandle(box, "w", { x: 100, y: 300 }, crop);
    expect(next.left).toBe(0);
    const bottom = cropFromHandle(box, "s", { x: 500, y: 900 }, crop);
    expect(bottom.bottom).toBe(0);
  });

  it("redimensionné depuis le coin visible, ce coin opposé reste en place", () => {
    const visible = croppedBox(box, crop);
    const pivot = boxPoint(visible, 0, 0);
    const grip = boxPoint(visible, 1, 1);
    const pointer = { x: pivot.x + 2 * (grip.x - pivot.x), y: pivot.y + 2 * (grip.y - pivot.y) };
    const r = scaleFromHandle({
      ...base,
      box: visible,
      center: { x: box.cx, y: box.cy },
      handle: "se",
      symmetric: false,
      pointer,
    });
    expect(r.scale).toBeCloseTo(2);
    // Image entière deux fois plus grande autour du pivot (450, 250) : nouveau centre (550, 350).
    expect(r.position).toEqual({ x: 50, y: 50 });
  });
});

describe("point d'ancrage", () => {
  // Position d'un point `l` du média dans le repère du clip (formule du rendu).
  const place = (
    p: { x: number; y: number },
    a: { x: number; y: number },
    l: { x: number; y: number },
    fit: number,
    k: { x: number; y: number },
    rot: number,
  ) => {
    const r = (rot * Math.PI) / 180;
    const lx = k.x * (l.x - a.x);
    const ly = k.y * (l.y - a.y);
    return {
      x: p.x + fit * a.x + Math.cos(r) * lx - Math.sin(r) * ly,
      y: p.y + fit * a.y + Math.sin(r) * lx + Math.cos(r) * ly,
    };
  };

  it("déplacer l'ancre ne bouge pas l'image (échelle, rotation et échelle séparée comprises)", () => {
    const fit = 0.5;
    const scale = 1.5;
    const scaleXy = { x: 2, y: 0.5 };
    const rotation = 30;
    const start = { anchor: { x: 10, y: -20 }, position: { x: 40, y: 15 } };
    const moved = moveAnchor({
      ...start,
      fit,
      scale,
      scaleXy,
      rotation,
      delta: { x: 33, y: -12 },
    });
    const k = { x: fit * scale * scaleXy.x, y: fit * scale * scaleXy.y };
    const l = { x: 120, y: 80 };
    const before = place(start.position, start.anchor, l, fit, k, rotation);
    const after = place(moved.position, moved.anchor, l, fit, k, rotation);
    expect(after.x).toBeCloseTo(before.x, 1);
    expect(after.y).toBeCloseTo(before.y, 1);
  });

  it("l'ancre arrive sous le pointeur", () => {
    const moved = moveAnchor({
      anchor: { x: 0, y: 0 },
      position: { x: 0, y: 0 },
      fit: 1,
      scale: 1,
      scaleXy: { x: 1, y: 1 },
      rotation: 0,
      delta: { x: 25, y: 10 },
    });
    expect(moved.anchor).toEqual({ x: 25, y: 10 });
    expect(moved.position).toEqual({ x: 0, y: 0 });
  });
});

describe("rotation continue", () => {
  it("franchir l'axe opposé au départ ne fait pas sauter l'angle de 360°", () => {
    // De 170° à -170° : le pointeur passe derrière le centre, 20° de plus et non -340°.
    expect(angleStep(170, -170)).toBeCloseTo(20);
    expect(angleStep(-170, 170)).toBeCloseTo(-20);
  });

  it("un petit mouvement donne son écart tel quel", () => {
    expect(angleStep(10, 25)).toBeCloseTo(15);
    expect(angleStep(25, 10)).toBeCloseTo(-15);
  });
});

describe("seuil de déplacement", () => {
  it("un tremblement de 2 px au clic ne transforme pas le calque", () => {
    expect(pastDragThreshold(1, 1)).toBe(false);
    expect(pastDragThreshold(2, 0)).toBe(false);
  });

  it("un vrai glissement transforme le calque", () => {
    expect(pastDragThreshold(3, 0)).toBe(true);
    expect(pastDragThreshold(-4, 5)).toBe(true);
  });
});

describe("pivot affiché (0.6)", () => {
  it("le pivot suit la position, l'ancre et le mouvement des comportements, puis les parents", () => {
    const base = clip("c", "m", 0, 10);
    const c: Clip = {
      ...base,
      props: {
        ...base.props,
        transform: {
          ...base.props.transform,
          position: { type: "static", value: { x: 100, y: 50 } },
          anchor: { x: 20, y: -10 },
        },
        behaviors: [
          {
            id: "b1",
            kind: "float",
            enabled: true,
            seed: 7,
            params: { rotation: { type: "static", value: 8 } },
          },
        ],
      },
    };
    // Flotter (graine 7) à 500 ms : dy = 8,836615 (valeur de référence partagée avec Rust).
    const p = pivotPoint(c, s(0.5), 0.5, { offset: { x: 0, y: 0 }, scale: 1, rotation: 0 });
    expect(p.x).toBeCloseTo(110, 3);
    expect(p.y).toBeCloseTo(50 - 5 + 8.836615, 3);
    expect(shownMotion(c, s(0.5)).rotation).toBeCloseTo(-3.217138, 3);
    // Un parent décalé de 10 px et deux fois plus grand.
    const parented = pivotPoint(c, 0, 0.5, { offset: { x: 10, y: 0 }, scale: 2, rotation: 0 });
    expect(parented.x).toBeCloseTo(230, 3);
  });
});
