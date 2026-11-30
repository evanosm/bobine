import { describe, expect, it } from "vitest";
import { regionOfDrawn } from "./trackRegion";

describe("Suivre une zone", () => {
  it("le cadre tracé (pixels depuis le centre du cadre) devient des fractions du cadre", () => {
    const region = regionOfDrawn(
      { center: { x: 192, y: -108 }, size: { x: 192, y: 108 } },
      { width: 1920, height: 1080 },
    );
    expect(region).toEqual({ x: 0.6, y: 0.4, w: 0.1, h: 0.1 });
  });
});
