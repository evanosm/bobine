import { describe, expect, it } from "vitest";
import { FIT_INSET, FIT_VIEW, frameRect, panBy, steppedZoom, zoomTo } from "./viewerView";

const area = { x: 100, y: 50, width: 800, height: 600 };
const hd = { width: 1920, height: 1080 };

describe("viewer zoom and pan", () => {
  it("fits a wide sequence in the panel and keeps a margin on every side of the frame", () => {
    const r = frameRect(area, hd, FIT_VIEW, 1);
    expect(r.width).toBeCloseTo(800 - 2 * FIT_INSET.side);
    expect(r.height).toBeCloseTo((800 - 2 * FIT_INSET.side) * (1080 / 1920));
    expect(r.x).toBeCloseTo(area.x + FIT_INSET.side);
    expect(r.y).toBeGreaterThanOrEqual(area.y + FIT_INSET.top);
    expect(r.y + r.height).toBeLessThanOrEqual(area.y + area.height - FIT_INSET.bottom + 1);
  });

  it("keeps the frame off the transport bar laid over the canvas in a tall panel", () => {
    const tall = { x: 0, y: 0, width: 800, height: 900 };
    const r = frameRect(tall, hd, FIT_VIEW, 1);
    expect(r.y + r.height).toBeLessThanOrEqual(tall.height - FIT_INSET.bottom + 1);
  });

  it("shows one sequence pixel per physical pixel at 100 %", () => {
    const r = frameRect(area, hd, { zoom: 1, pan: { x: 0, y: 0 } }, 2);
    expect(r.width).toBeCloseTo(960);
    expect(r.height).toBeCloseTo(540);
  });

  it("keeps the point under the pointer still while zooming", () => {
    const at = { x: 300, y: 200 };
    const before = frameRect(area, hd, FIT_VIEW, 1);
    const u = (at.x - before.x) / before.width;
    const v = (at.y - before.y) / before.height;
    const view = zoomTo(FIT_VIEW, area, hd, 1, 1, at);
    const after = frameRect(area, hd, view, 1);
    expect(after.x + u * after.width).toBeCloseTo(at.x);
    expect(after.y + v * after.height).toBeCloseTo(at.y);
  });

  it("never lets the image leave the panel", () => {
    const view = panBy(FIT_VIEW, area, hd, 1, 5000, -5000);
    const r = frameRect(area, hd, view, 1);
    expect(r.x).toBeLessThan(area.x + area.width);
    expect(r.y + r.height).toBeGreaterThan(area.y);
  });

  it("caps the zoom so the frame stays drawable by the GPU", () => {
    const view = zoomTo(FIT_VIEW, area, hd, 1, 100);
    expect((view.zoom ?? 0) * 1920).toBeLessThanOrEqual(8192);
  });

  it("steps through the menu zoom levels", () => {
    expect(steppedZoom(0.42, 1)).toBe(0.5);
    expect(steppedZoom(1, -1)).toBe(0.75);
    expect(steppedZoom(4, 1)).toBe(4);
  });
});
