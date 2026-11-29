import { describe, expect, it } from "vitest";
import { averageHex } from "./colorPick";

/** Image `w` × `h` d'une seule couleur, sauf `odd` posé au pixel (ox, oy). */
function image(w: number, h: number, rgb: number[], odd?: { x: number; y: number; rgb: number[] }) {
  const data = new Uint8ClampedArray(w * h * 4);
  for (let i = 0; i < w * h; i++) data.set([...rgb, 255], i * 4);
  if (odd) data.set([...odd.rgb, 255], (odd.y * w + odd.x) * 4);
  return data;
}

describe("pipette", () => {
  it("lit la couleur d'un fond vert uni", () => {
    expect(averageHex(image(8, 8, [0, 177, 64]), 8, 8, 4, 4)).toBe("#00b140");
  });

  it("fait la moyenne de 3 × 3 pixels : un pixel isolé ne fausse pas la clé", () => {
    const data = image(8, 8, [0, 180, 0], { x: 4, y: 4, rgb: [255, 255, 255] });
    // (8 × 0 + 255) / 9 = 28, (8 × 180 + 255) / 9 = 188.
    expect(averageHex(data, 8, 8, 4, 4)).toBe("#1cbc1c");
  });

  it("reste dans l'image au bord", () => {
    expect(averageHex(image(4, 4, [10, 20, 30]), 4, 4, 0, 0)).toBe("#0a141e");
  });
});
