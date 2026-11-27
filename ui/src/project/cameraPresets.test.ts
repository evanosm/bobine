import { describe, expect, it } from "vitest";
import raw from "../../../presets/camera.json";
import type { Clip, Command_Deserialize } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import {
  CAMERA_PRESETS,
  cameraPresetCommands,
  MAX_NOISE_KEYS,
  parseCameraPresets,
  presetWindow,
} from "./cameraPresets";

const fps = { num: 30, den: 1 };
const sequence = { width: 1920, height: 1080, fps };
const second = FLICKS_PER_SECOND;
const frame = second / 30;

function camera(duration = 4 * second): Clip {
  return {
    id: "cam",
    source: { type: "camera" },
    source_in: 0,
    timeline_start: 10 * second,
    duration,
    enabled: true,
    props: {
      transform: {
        position: { type: "static", value: { x: 0, y: 0 } },
        scale: { type: "static", value: 1 },
        rotation: { type: "static", value: 0 },
      },
      opacity: { type: "static", value: 1 },
    },
  } as unknown as Clip;
}

const preset = (id: string) => {
  const found = CAMERA_PRESETS.find((p) => p.id === id);
  if (!found) throw new Error(id);
  return found;
};
const keysOf = (commands: Command_Deserialize[], prop: string) =>
  commands.flatMap((c) => (c.type === "SetKeyframe" && c.prop === prop ? [c] : []));

describe("préréglages de caméra (presets/camera.json)", () => {
  it("lit les cinq préréglages du fichier partagé avec Bob", () => {
    expect(CAMERA_PRESETS.map((p) => p.id)).toEqual([
      "travelling",
      "slow_zoom",
      "impact_zoom",
      "shake",
      "handheld",
    ]);
    expect(parseCameraPresets(raw)).toHaveLength(5);
  });

  it("écarte un préréglage mal formé", () => {
    const bad = {
      version: 1,
      presets: [
        {
          id: "a",
          window: "clip",
          keys: [{ prop: "opacity", at: 0, value: 1, easing: { type: "linear" } }],
        },
        { id: "b", window: "playhead", keys: [] },
        {
          id: "c",
          window: "clip",
          noise: { seed: 1, rate: 0, position: 1, rotation: 1, decay: true },
        },
      ],
    };
    expect(parseCameraPresets(bad)).toEqual([]);
  });

  it("pose un zoom lent sur tout le clip, du zoom actuel à 115 %", () => {
    const keys = keysOf(cameraPresetCommands(preset("slow_zoom"), camera(), 0, sequence), "scale");
    expect(keys.map((k) => [k.time, k.value])).toEqual([
      [0, 1],
      [4 * second - frame, 1.15],
    ]);
  });

  it("recule un zoom d'impact posé trop près de la fin du clip", () => {
    const clip = camera();
    const window = presetWindow(
      preset("impact_zoom"),
      clip,
      clip.timeline_start + clip.duration,
      fps,
    );
    expect(window.end).toBeLessThanOrEqual(clip.duration - frame);
    expect(window.end - window.start).toBe(6 * frame);
  });

  it("donne la même secousse à chaque fois (graine fixe), éteinte à la fin", () => {
    const clip = camera();
    const a = cameraPresetCommands(preset("shake"), clip, clip.timeline_start + second, sequence);
    const b = cameraPresetCommands(preset("shake"), clip, clip.timeline_start + second, sequence);
    expect(a).toEqual(b);
    const position = keysOf(a, "position");
    expect(position.length).toBeGreaterThan(5);
    expect(position[0]?.value).toEqual({ x: 0, y: 0 });
    expect(position.at(-1)?.value).toEqual({ x: 0, y: 0 });
    expect(position.every((k) => k.time % 1 === 0)).toBe(true);
  });

  it("borne le nombre de clés d'une caméra à main sur un long clip", () => {
    const long = camera(3600 * second);
    const keys = keysOf(cameraPresetCommands(preset("handheld"), long, 0, sequence), "rotation");
    expect(keys.length).toBeLessThanOrEqual(MAX_NOISE_KEYS + 1);
  });

  it("remplace les keyframes déjà posées dans la fenêtre, pas les autres", () => {
    const clip = camera();
    clip.props.transform.scale = {
      type: "keyframed",
      value: [
        { time: 0, value: 1, easing: { type: "linear" } },
        { time: 2 * second, value: 2, easing: { type: "linear" } },
        { time: 4 * second - frame, value: 1, easing: { type: "linear" } },
      ],
    };
    const commands = cameraPresetCommands(
      preset("impact_zoom"),
      clip,
      clip.timeline_start + 2 * second,
      sequence,
    );
    const removed = commands.flatMap((c) => (c.type === "RemoveKeyframe" ? [c.time] : []));
    expect(removed).toEqual([2 * second]);
    // Le zoom part de la valeur à la tête de lecture (2) et monte de 30 %.
    expect(keysOf(commands, "scale").map((k) => k.value)).toEqual([2, 2.6]);
  });
});
