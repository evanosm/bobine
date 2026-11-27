import { describe, expect, it } from "vitest";
import { canvasPlacement, FRAME_HEADER_BYTES, frameUrl, parseFrameHeader } from "./webviewFrames";

/** Réponse du moteur : en-tête de `viewer_webview.rs` puis `width × height` pixels. */
function frame(width: number, height: number): ArrayBuffer {
  const buffer = new ArrayBuffer(FRAME_HEADER_BYTES + width * height * 4);
  const view = new DataView(buffer);
  view.setUint32(0, 42, true);
  view.setUint32(4, width, true);
  view.setUint32(8, height, true);
  view.setFloat32(16, 200, true);
  view.setFloat32(20, 100, true);
  view.setFloat32(24, 1400, true);
  view.setFloat32(28, 787.5, true);
  view.setFloat64(32, 1_790_000_000_000.5, true);
  return buffer;
}

describe("viewer dessiné par la webview", () => {
  it("lit le numéro, la taille, le rectangle et l'instant de publication de l'image", () => {
    expect(parseFrameHeader(frame(4, 2))).toEqual({
      number: 42,
      width: 4,
      height: 2,
      rect: { x: 200, y: 100, width: 1400, height: 787.5 },
      publishedMs: 1_790_000_000_000.5,
    });
  });

  it("refuse une réponse tronquée", () => {
    expect(parseFrameHeader(frame(4, 2).slice(0, FRAME_HEADER_BYTES + 3))).toBeNull();
    expect(parseFrameHeader(new ArrayBuffer(10))).toBeNull();
  });

  it("pose le canvas au rectangle composé, en pixels CSS du trou du viewer", () => {
    // Rectangle en pixels physiques sur un écran Retina, trou à (50, 40) dans la fenêtre.
    const rect = { x: 200, y: 100, width: 1400, height: 787.5 };
    expect(canvasPlacement(rect, { left: 50, top: 40 }, 2)).toEqual({
      left: 50,
      top: 10,
      width: 700,
      height: 393.75,
    });
  });

  it("renvoie la dernière image reçue et ses mesures dans la requête suivante", () => {
    expect(frameUrl(0)).toBe("bobine-viewer://localhost/frame?after=0");
    expect(frameUrl(7, { latency: 12.345, draw: 1 })).toBe(
      "bobine-viewer://localhost/frame?after=7&latency=12.35&draw=1.00",
    );
  });
});
