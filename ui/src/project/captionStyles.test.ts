import { describe, expect, it } from "vitest";
import type { Sequence } from "../bindings";
import {
  applyStyleCommand,
  CAPTION_STYLES,
  captionLook,
  captionStyleOf,
  captionWords,
} from "./captionStyles";

const wide = { width: 1920, height: 1080 } as Sequence;
const vertical = { width: 1080, height: 1920 } as Sequence;

describe("caption styles", () => {
  it("offers ten ready styles, each with a distinct look", () => {
    expect(CAPTION_STYLES).toHaveLength(10);
    const looks = CAPTION_STYLES.map((id) => JSON.stringify(captionLook(id, wide).style));
    expect(new Set(looks).size).toBe(10);
  });

  it("highlights the active word only in the styles that call for it", () => {
    const modes = Object.fromEntries(
      CAPTION_STYLES.map((id) => [id, captionLook(id, wide).highlight?.mode ?? null]),
    );
    expect(modes).toEqual({
      pill: null,
      karaoke: "accent",
      word: "single",
      outline: null,
      marker: "accent",
      soft: null,
      podcast: "accent",
      news: "dim",
      gaming: null,
      streamer: null,
    });
  });

  // Mêmes valeurs que `a_look_has_the_same_sizes_as_the_interface` (crates/ai/src/caption_looks.rs).
  it("gives the same sizes as Bob", () => {
    const karaoke = captionLook("karaoke", vertical);
    expect([karaoke.style.font_size, karaoke.position]).toEqual([54, { x: 0, y: 352 }]);
    const podcast = captionLook("podcast", vertical);
    expect([podcast.style.font_size, podcast.position]).toEqual([63, { x: 0, y: 154 }]);
    const pill = captionLook("pill", wide);
    expect([pill.style.font_size, pill.position]).toEqual([48, { x: 0, y: 410 }]);
  });

  it("applies a style to the whole track with one command", () => {
    const command = applyStyleCommand({ id: "caps" }, "karaoke", wide);
    expect(command).toMatchObject({ type: "SetCaptionStyle", track: "caps" });
    expect(command).toMatchObject({ highlight: { mode: "accent", color: "#FFE600" } });
  });

  it("keeps the block above the bottom safe zone in vertical, however big the style is", () => {
    for (const id of CAPTION_STYLES) {
      const { style, position } = captionLook(id, vertical);
      const size = style.font_size ?? 0;
      // Bas du bloc de deux lignes, depuis le centre de l'image : au plus 25 % de la hauteur.
      expect((position.y ?? 0) + size * 1.2 + (style.background?.padding ?? 0)).toBeLessThanOrEqual(
        vertical.height * 0.25,
      );
    }
  });

  it("shrinks a wide uppercase style in vertical so sixteen capitals still fit one line", () => {
    const { style } = captionLook("karaoke", vertical);
    // 16 caractères de 0,78 em de large, avec l'agrandissement du mot actif.
    expect(16 * 0.78 * 1.12 * (style.font_size ?? 0)).toBeLessThanOrEqual(vertical.width * 0.7);
  });

  it("wraps every style inside the side margins", () => {
    for (const id of CAPTION_STYLES) {
      expect(captionLook(id, vertical).style.max_width).toBeLessThanOrEqual(vertical.width * 0.85);
    }
  });

  it("recognizes the style a subtitle wears", () => {
    const { style, highlight } = captionLook("word", wide);
    expect(
      captionStyleOf(
        { font_family: style.font_family ?? "", font_weight: style.font_weight ?? 0 },
        highlight,
      ),
    ).toBe("word");
    expect(captionStyleOf({ font_family: "Arial", font_weight: 400 }, null)).toBeNull();
  });

  it("reads the words per caption of the styles that set one, like Bob", () => {
    expect(captionWords("podcast")).toBe(3);
    expect(captionWords("gaming")).toBe(2);
    expect(captionWords("pill")).toBeNull();
  });
});
