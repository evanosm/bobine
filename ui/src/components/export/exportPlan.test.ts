import { describe, expect, it } from "vitest";
import { clock, framingEffect, framingRects } from "./exportPlan";

const WIDE = 16 / 9;
const TALL = 9 / 16;

describe("cadrage de l'export", () => {
  it("coupe les côtés quand une séquence 16:9 sort en vertical et remplit le cadre", () => {
    expect(framingEffect(WIDE, TALL, "fill")).toBe("cropSides");
    const { frameW, image } = framingRects(WIDE, TALL, "fill");
    expect(image.h).toBeCloseTo(1);
    expect(image.w).toBeGreaterThan(frameW);
    expect(image.x).toBeLessThan(0);
  });

  it("met des bandes en haut et en bas quand une séquence 16:9 tient dans un cadre vertical", () => {
    expect(framingEffect(WIDE, TALL, "fit")).toBe("barsTop");
    const { frameW, image } = framingRects(WIDE, TALL, "fit");
    expect(image.w).toBeCloseTo(frameW);
    expect(image.h).toBeLessThan(1);
  });

  it("met des bandes sur les côtés quand une séquence verticale sort en 16:9", () => {
    expect(framingEffect(TALL, WIDE, "fit")).toBe("barsSides");
    expect(framingEffect(TALL, WIDE, "fill")).toBe("cropTop");
  });

  it("déforme l'image à l'étirement et ne touche à rien quand les formats sont identiques", () => {
    expect(framingEffect(WIDE, TALL, "stretch")).toBe("stretch");
    const { frameW, image } = framingRects(WIDE, TALL, "stretch");
    expect(image).toEqual({ x: 0, y: 0, w: frameW, h: 1 });
    expect(framingEffect(WIDE, 1920 / 1080, "fill")).toBe("same");
  });
});

describe("repères de l'export", () => {
  it("écrit une plage en minutes et secondes", () => {
    expect(clock(12.9)).toBe("0:12");
    expect(clock(65)).toBe("1:05");
  });
});
