import { describe, expect, it } from "vitest";
import type { Clip, Command_Deserialize, TextStyle } from "../bindings";
import { clip, project, s, track } from "./fixtures.test-utils";
import { addGraphicCommands } from "./graphics";
import {
  animationCommands,
  cellOf,
  cellPosition,
  lookOf,
  lookStyle,
  safeZoneMargins,
  TEXT_ANIMATIONS,
  TEXT_LOOKS,
  TITLE_TEMPLATES,
  templateStyle,
  unitCount,
} from "./textPresets";

const fps = { num: 30, den: 1 };

function textClip(text: string, duration = 4): Clip {
  const base = clip("t", "m", 0, duration);
  return {
    ...base,
    source: {
      type: "text",
      text,
      style: {
        font_family: "Montserrat",
        font_weight: 800,
        italic: false,
        font_size: 96,
        fill: { type: "solid", color: "#FFFFFF" },
        stroke: { enabled: false, color: "#000000", width: 8 },
        shadow: { enabled: false, color: "#00000099", offset: { x: 0, y: 6 }, blur: 8 },
        glow: { enabled: false, color: "#FFFFFFAA", radius: 16 },
        background: {
          enabled: false,
          color: "#000000B3",
          shape: "box",
          padding: 24,
          corner_radius: 12,
        },
        align: "center",
        letter_spacing: 0,
        line_height: 1.2,
        uppercase: false,
        max_width: 0,
        reveal_unit: "word",
        reveal_effect: "fade",
      },
      reveal: { type: "static", value: 1 },
    },
  };
}

function keyframes(commands: Command_Deserialize[], prop: string) {
  return commands.flatMap((c) => (c.type === "SetKeyframe" && c.prop === prop ? [c] : []));
}

describe("modèles de titres et positions", () => {
  it("adapte la taille d'un titre au petit côté de la séquence", () => {
    const sequence = project().sequences[0];
    if (!sequence) throw new Error("fixture");
    const wide = templateStyle("title", sequence);
    const vertical = templateStyle("title", { ...sequence, width: 1080, height: 1920 });
    expect(wide.style.font_size).toBe(vertical.style.font_size);
    for (const template of TITLE_TEMPLATES) {
      expect(templateStyle(template, sequence).style.font_size).toBeGreaterThan(0);
    }
  });

  it("colle une case du bord à la marge de 5 % et centre la case du milieu", () => {
    const base = project().sequences[0];
    if (!base) throw new Error("fixture");
    const sequence = { ...base, width: 1920, height: 1080 };
    const size = { width: 400, height: 100 };
    // Bas gauche : bord gauche du calque à 96 px (5 %), bas à 1026 px.
    expect(cellPosition({ col: 0, row: 2 }, sequence, size)).toEqual({ x: -664, y: 436 });
    expect(cellPosition({ col: 1, row: 1 }, sequence, size)).toEqual({ x: 0, y: 0 });
    // Un calque plus large que la place reste centré.
    expect(cellPosition({ col: 2, row: 1 }, sequence, { width: 2000, height: 100 }).x).toBe(0);
  });

  it("retrouve la case d'un calque posé par la grille, rien pour une place à la main", () => {
    const base = project().sequences[0];
    if (!base) throw new Error("fixture");
    const size = { width: 300, height: 80 };
    const at = cellPosition({ col: 2, row: 0 }, base, size);
    expect(cellOf(at, base, size)).toEqual({ col: 2, row: 0 });
    expect(cellOf({ x: at.x + 40, y: at.y }, base, size)).toBeNull();
  });

  it("un style prêt pose toute l'apparence et se reconnaît ensuite", () => {
    for (const look of TEXT_LOOKS) {
      const patch = lookStyle(look, 96);
      // Toute l'apparence est posée : un style ne garde rien du précédent.
      expect(patch.background).toBeTruthy();
      expect(patch.stroke).toBeTruthy();
      expect(patch.fill).toBeTruthy();
      expect(lookOf({ ...plainStyle(), ...patch } as TextStyle)).toBe(look);
    }
    expect(lookOf(plainStyle())).toBeNull();
  });

  it("le bandeau d'un style prêt suit la taille de la police", () => {
    expect(lookStyle("blackBand", 100).background?.padding).toBe(25);
    expect(lookStyle("blackBand", 200).background?.padding).toBe(50);
    expect(lookStyle("yellow", 100).background?.enabled).toBe(false);
  });

  it("met les zones sûres à l'échelle de la séquence", () => {
    const sequence = project().sequences[0];
    if (!sequence) throw new Error("fixture");
    const vertical = { ...sequence, width: 1080, height: 1920 };
    expect(safeZoneMargins("tiktok", vertical).top).toBe(130);
    expect(safeZoneMargins("tiktok", { ...vertical, width: 540, height: 960 }).top).toBe(65);
  });

  it("garde une zone sûre de réseau proportionnée sur une séquence 16:9", () => {
    const sequence = project().sequences[0];
    if (!sequence) throw new Error("fixture");
    const wide = { ...sequence, width: 1920, height: 1080 };
    // 16:9 dans l'écran du téléphone : bandes noires au-dessus et au-dessous, l'interface du haut
    // et du bas tombe dessus ; seuls les côtés de l'image sont recouverts, à la même échelle.
    const m = safeZoneMargins("tiktok", wide);
    expect(m.top).toBe(0);
    expect(m.bottom).toBe(0);
    expect(m.left).toBeCloseTo((60 * 1920) / 1080);
    expect(m.right).toBeCloseTo((164 * 1920) / 1080);
  });
});

describe("animations d'entrée et de sortie", () => {
  it("produit des keyframes normales pour un fondu d'entrée", () => {
    const commands = animationCommands(textClip("Bonjour"), "fade", "in", fps);
    const keys = keyframes(commands, "opacity");
    expect(keys.map((k) => [k.time, k.value])).toEqual([
      [0, 0],
      [s(0.4), 1],
    ]);
  });

  it("place une sortie à la fin du clip", () => {
    const commands = animationCommands(textClip("Bonjour", 3), "pop", "out", fps);
    const times = keyframes(commands, "scale").map((k) => k.time);
    expect(Math.max(...times)).toBe(s(3));
    expect(Math.min(...times)).toBe(s(2.6));
  });

  it("anime une cascade par mot avec un délai par mot", () => {
    const commands = animationCommands(textClip("un deux trois"), "cascadeWords", "in", fps, {
      duration: 0.4,
      delay: 0.1,
    });
    const style = commands.find((c) => c.type === "SetTextStyle");
    expect(style).toMatchObject({ style: { reveal_unit: "word" } });
    const reveal = keyframes(commands, "text_reveal");
    expect(reveal.map((k) => [k.time, k.value])).toEqual([
      [0, 0],
      [s(0.3), 1],
    ]);
  });

  it("ne produit rien pour « aucune » et toutes les keyframes restent dans le clip", () => {
    const short = textClip("a b c d e f g h", 0.5);
    expect(animationCommands(short, "none", "in", fps)).toEqual([]);
    for (const animation of TEXT_ANIMATIONS) {
      for (const side of ["in", "out"] as const) {
        for (const c of animationCommands(short, animation, side, fps)) {
          if (c.type === "SetKeyframe") {
            expect(c.time).toBeGreaterThanOrEqual(0);
            expect(c.time).toBeLessThanOrEqual(short.duration);
          }
        }
      }
    }
  });

  it("compte les mots et les lettres comme le moteur", () => {
    expect(unitCount("  Bonjour   le monde ", "word")).toBe(3);
    expect(unitCount("é a", "letter")).toBe(2);
  });
});

describe("poser un texte", () => {
  it("utilise la piste vidéo libre à la tête de lecture", () => {
    const p = project();
    const result = addGraphicCommands(p, 2, { kind: "text", text: "Titre" });
    expect(result?.commands).toHaveLength(1);
    expect(result?.commands[0]).toMatchObject({ type: "AddTextClip", track: "v1", text: "Titre" });
  });

  it("crée une piste au-dessus quand la place est prise", () => {
    const p = project([track("v1", "video", [clip("c", "m", 0, 10)]), track("a1", "audio")]);
    const result = addGraphicCommands(p, 2, { kind: "text", text: "Titre" });
    expect(result?.commands.map((c) => c.type)).toEqual(["AddTrack", "AddTextClip"]);
    const [addTrack, addText] = result?.commands ?? [];
    expect(addTrack).toMatchObject({ kind: "video", index: 0 });
    if (addTrack?.type === "AddTrack") expect(addText).toMatchObject({ track: addTrack.id });
  });
});

/** Le style d'un texte neuf (sans style prêt). */
function plainStyle(): TextStyle {
  const source = textClip("x").source;
  if (source.type !== "text") throw new Error("fixture");
  return source.style;
}
