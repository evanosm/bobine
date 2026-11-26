import { describe, expect, it } from "vitest";
import { EDGE_SCROLL_ZONE, edgeScrollSpeed } from "./geometry";

describe("edgeScrollSpeed", () => {
  it("does not scroll while the playhead is dragged away from the edges", () => {
    expect(edgeScrollSpeed(400, 800)).toBe(0);
    expect(edgeScrollSpeed(EDGE_SCROLL_ZONE, 800)).toBe(0);
  });

  it("scrolls left near the left edge and right near the right edge", () => {
    expect(edgeScrollSpeed(10, 800)).toBeLessThan(0);
    expect(edgeScrollSpeed(790, 800)).toBeGreaterThan(0);
  });

  it("goes faster the further past the edge, up to a cap", () => {
    expect(edgeScrollSpeed(830, 800)).toBeGreaterThan(edgeScrollSpeed(790, 800));
    expect(edgeScrollSpeed(5000, 800)).toBe(edgeScrollSpeed(9000, 800));
  });
});
