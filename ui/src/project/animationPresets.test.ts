import { describe, expect, it } from "vitest";
import raw from "../../../presets/animations.json";
import type { Clip, Command_Deserialize } from "../bindings";
import {
  ANIMATION_PRESETS,
  parsePresets,
  presetById,
  presetCommands,
  presetsOf,
  presetWindow,
} from "./animationPresets";
import { clip as mediaClip, s } from "./fixtures.test-utils";

const sequence = { width: 1920, height: 1080, fps: { num: 30, den: 1 } };

function preset(id: string) {
  const found = presetById(id);
  if (!found) throw new Error(id);
  return found;
}

const keys = (commands: Command_Deserialize[]) =>
  commands.filter((c) => c.type === "SetKeyframe") as Extract<
    Command_Deserialize,
    { type: "SetKeyframe" }
  >[];

describe("préréglages d'animation en JSON", () => {
  it("chaque préréglage du fichier est valide (aucun n'est écarté)", () => {
    expect(ANIMATION_PRESETS).toHaveLength((raw as { presets: unknown[] }).presets.length);
    const ids = ANIMATION_PRESETS.map((p) => p.id);
    expect(new Set(ids).size).toBe(ids.length);
    for (const kind of ["entry", "exit", "emphasis"] as const)
      expect(presetsOf(kind).length).toBeGreaterThanOrEqual(4);
  });

  it("un préréglage mal formé est écarté, le reste est gardé", () => {
    const parsed = parsePresets({
      version: 1,
      presets: [
        {
          id: "ok",
          kind: "entry",
          duration: 1,
          keys: [{ prop: "opacity", at: 0, value: 0, easing: { type: "linear" } }],
        },
        {
          id: "bad",
          kind: "entry",
          duration: 1,
          keys: [{ prop: "volume_db", at: 0, value: 0, easing: { type: "linear" } }],
        },
        {
          id: "late",
          kind: "exit",
          duration: 1,
          keys: [{ prop: "opacity", at: 2, value: 0, easing: { type: "linear" } }],
        },
      ],
    });
    expect(parsed.map((p) => p.id)).toEqual(["ok"]);
    expect(parsePresets({ version: 2, presets: [] })).toEqual([]);
  });

  it("une entrée part du début du clip et finit sur la valeur posée", () => {
    const c = mediaClip("c", "m", 0, 5);
    c.props.transform.position = { type: "static", value: { x: 100, y: 0 } };
    const set = keys(presetCommands(c, preset("slide_up_in"), sequence, { duration: 0.5 }));
    const position = set.filter((k) => k.prop === "position");
    // 0,08 du petit côté (1080) = 86 px sous la position posée, puis la position posée à 0,5 s.
    expect(position.map((k) => [k.time, k.value])).toEqual([
      [0, { x: 100, y: 86 }],
      [s(0.5), { x: 100, y: 0 }],
    ]);
  });

  it("une sortie finit au bout du clip, l'opacité suit celle du clip", () => {
    const c = mediaClip("c", "m", 0, 4);
    c.props.opacity = { type: "static", value: 0.8 };
    const set = keys(presetCommands(c, preset("fade_out"), sequence, { duration: 1 }));
    expect(set.map((k) => [k.time, k.value])).toEqual([
      [s(3), 0.8],
      [s(4), 0],
    ]);
  });

  it("une emphase est centrée sur la tête de lecture, au milieu du clip sinon", () => {
    const c = mediaClip("c", "m", 0, 10);
    expect(presetWindow(c, preset("pulse"), 1, s(2))).toEqual({ from: s(1.5), to: s(2.5) });
    expect(presetWindow(c, preset("pulse"), 1, null)).toEqual({ from: s(4.5), to: s(5.5) });
    // Près du bord : la fenêtre reste dans le clip.
    expect(presetWindow(c, preset("pulse"), 1, s(9.9))).toEqual({ from: s(9), to: s(10) });
  });

  it("appliquer remplace l'animation déjà posée dans la fenêtre (une seule transaction)", () => {
    const c: Clip = mediaClip("c", "m", 0, 5);
    c.props.opacity = {
      type: "keyframed",
      value: [
        { time: 0, value: 0, easing: { type: "linear" } },
        { time: s(0.4), value: 1, easing: { type: "linear" } },
      ],
    };
    const commands = presetCommands(c, preset("zoom_in"), sequence, { duration: 0.6 });
    const removed = commands.filter((k) => k.type === "RemoveKeyframe");
    expect(removed).toHaveLength(2);
    // La valeur posée reste celle de la fin de l'ancienne entrée (1), pas la keyframe de départ.
    const opacity = keys(commands).filter((k) => k.prop === "opacity");
    expect(opacity.at(-1)?.value).toBe(1);
    expect(commands.indexOf(removed[0] as Command_Deserialize)).toBeLessThan(
      commands.findIndex((k) => k.type === "SetKeyframe"),
    );
  });
});
