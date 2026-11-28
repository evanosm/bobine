import { describe, expect, it } from "vitest";
import { formatFrames, frameInImage, presetSize, ratioLabel } from "./exportFormats";
import { defaultVideo, type Preset } from "./exportShared";

function preset(id: string, width: number | null, height: number | null, video = true): Preset {
  return {
    version: 1,
    id,
    name: id,
    name_key: null,
    builtin: true,
    settings: {
      container: video ? "mp4" : "wav",
      video: video ? { ...defaultVideo(), width, height } : null,
      audio: { codec: "pcm", sample_rate: 48000, channels: 2, bitrate_kbps: 0, loudness: null },
      subtitles: "burned",
    },
  };
}

const HD = { width: 1920, height: 1080 };
const PRESETS = [
  preset("youtube", 1920, 1080),
  preset("master", null, null),
  preset("shorts", 1080, 1920),
  preset("square", 1080, 1080),
  preset("audio", null, null, false),
];

describe("formats d'export sur l'image", () => {
  it("écrit le rapport en petite fraction", () => {
    expect(ratioLabel({ width: 1920, height: 1080 })).toBe("16:9");
    expect(ratioLabel({ width: 1080, height: 1920 })).toBe("9:16");
    expect(ratioLabel({ width: 1080, height: 1350 })).toBe("4:5");
    expect(ratioLabel({ width: 2048, height: 858 })).toBe("2.39:1");
  });

  it("un préréglage qui garde la taille prend celle de la séquence ; l'audio seul n'en a pas", () => {
    expect(presetSize(PRESETS[1] as Preset, HD)).toEqual(HD);
    expect(presetSize(PRESETS[4] as Preset, HD)).toBeNull();
  });

  it("un cadre par rapport d'image, du plus grand au plus petit, sans l'audio seul", () => {
    const frames = formatFrames(PRESETS, HD, { id: "youtube", mode: "fill" }, new Set());
    expect(frames.map((f) => f.label)).toEqual(["16:9", "1:1", "9:16"]);
    expect(frames[0]?.selected).toBe(true);
    expect(frames[0]?.rect).toEqual({ x: 0, y: 0, w: 1, h: 1 });
    // Pastilles alternées : deux cadres centrés n'ont jamais la leur au même coin.
    expect(frames.map((f) => f.corner)).toEqual(["top-left", "top-right", "bottom-left"]);
  });

  it("le cadre carré d'une séquence 16:9 est le carré central de l'image", () => {
    const square = formatFrames(PRESETS, HD, null, new Set()).find((f) => f.label === "1:1");
    expect(square?.rect.h).toBeCloseTo(1);
    expect(square?.rect.w).toBeCloseTo(9 / 16);
    expect(square?.rect.x).toBeCloseTo((1 - 9 / 16) / 2);
  });

  it("le cadre d'un rapport déjà choisi garde le préréglage choisi (Master reste Master)", () => {
    const frames = formatFrames(PRESETS, HD, { id: "master", mode: "fill" }, new Set());
    expect(frames[0]?.presetId).toBe("master");
    const other = formatFrames(PRESETS, HD, { id: "square", mode: "fill" }, new Set());
    expect(other[0]?.presetId).toBe("youtube");
  });

  it("un format vertical refusé par Rust est marqué refusé, pas retiré", () => {
    const frames = formatFrames(PRESETS, HD, null, new Set(["shorts"]));
    expect(frames.find((f) => f.label === "9:16")?.refused).toBe(true);
    expect(frames.find((f) => f.label === "1:1")?.refused).toBe(false);
  });

  it("en mode ajuster, le cadre déborde l'image (bandes)", () => {
    const rect = frameInImage(16 / 9, 1, "fit");
    expect(rect.w).toBeCloseTo(1);
    expect(rect.h).toBeGreaterThan(1);
    expect(rect.y).toBeLessThan(0);
  });
});
