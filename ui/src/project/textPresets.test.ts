import { describe, expect, it } from "vitest";
import type { Clip, Command_Deserialize } from "../bindings";
import { clip, project, s, track } from "./fixtures.test-utils";
import { addGraphicCommands } from "./graphics";
import {
  animationCommands,
  quickPosition,
  safeZoneMargins,
  TEXT_ANIMATIONS,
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

  it("place les sous-titres à 65 % de la hauteur", () => {
    const base = project().sequences[0];
    if (!base) throw new Error("fixture");
    // Centre du cadre à 50 %, +15 % = 65 %.
    expect(quickPosition("captions", { ...base, width: 1080, height: 1920 })).toEqual({
      x: 0,
      y: 288,
    });
  });

  it("met les zones sûres à l'échelle de la séquence", () => {
    const sequence = project().sequences[0];
    if (!sequence) throw new Error("fixture");
    const vertical = { ...sequence, width: 1080, height: 1920 };
    expect(safeZoneMargins("tiktok", vertical).top).toBe(130);
    expect(safeZoneMargins("tiktok", { ...vertical, width: 540, height: 960 }).top).toBe(65);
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
