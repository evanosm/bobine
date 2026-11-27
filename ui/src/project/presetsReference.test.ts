import { describe, expect, it } from "vitest";
import type { Clip, Command_Deserialize } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import { ANIMATION_PRESETS, presetCommands } from "./animationPresets";
import { CAMERA_PRESETS, cameraPresetCommands, seeded } from "./cameraPresets";

/**
 * Valeurs de référence communes avec Bob (0.6-E) : `presets/reference.json` est comparé ici ET
 * dans `crates/ai/tests/presets_reference.rs` (préréglages recalculés en Rust par
 * `crates/ai/src/presets.rs`). Un écart d'un côté = les deux calculs ont divergé.
 * Régénérer (après un changement voulu des préréglages) :
 * `pnpm --dir ui exec vitest run src/project/presetsReference.test.ts -u`
 */

type Base = {
  timeline_start: number;
  duration: number;
  position: { x: number; y: number };
  scale: number;
  rotation: number;
  opacity: number;
};
type Case = {
  kind: "camera" | "animation";
  preset: string;
  clip: Base;
  /** Caméra : instant de la séquence ; animation : relatif au clip, `null` = aucun. */
  playhead: number | null;
};

const second = FLICKS_PER_SECOND;
const sequence = { width: 1920, height: 1080, fps: { num: 30, den: 1 } };
const base: Base = {
  timeline_start: 10 * second,
  duration: 4 * second,
  position: { x: 100, y: -50 },
  scale: 1.2,
  rotation: 3,
  opacity: 0.8,
};

const CASES: Case[] = [
  { kind: "camera", preset: "shake", clip: base, playhead: 11 * second },
  { kind: "camera", preset: "handheld", clip: base, playhead: 11 * second },
  { kind: "camera", preset: "slow_zoom", clip: base, playhead: 11 * second },
  { kind: "camera", preset: "travelling", clip: base, playhead: 11 * second },
  { kind: "camera", preset: "impact_zoom", clip: base, playhead: 13.9 * second },
  { kind: "animation", preset: "pop_in", clip: base, playhead: null },
  { kind: "animation", preset: "slide_up_out", clip: base, playhead: null },
  { kind: "animation", preset: "pulse", clip: base, playhead: second },
  { kind: "animation", preset: "wobble", clip: base, playhead: null },
];

function clipOf(b: Base): Clip {
  const fixed = <T>(value: T) => ({ type: "static" as const, value });
  return {
    id: "c",
    source: { type: "null" },
    source_in: 0,
    timeline_start: b.timeline_start,
    duration: b.duration,
    enabled: true,
    props: {
      transform: {
        position: fixed(b.position),
        scale: fixed(b.scale),
        rotation: fixed(b.rotation),
        scale_xy: fixed({ x: 1, y: 1 }),
      },
      opacity: fixed(b.opacity),
    },
  } as unknown as Clip;
}

function commandsOf(c: Case): Command_Deserialize[] {
  const clip = clipOf(c.clip);
  if (c.kind === "camera") {
    const preset = CAMERA_PRESETS.find((p) => p.id === c.preset);
    if (!preset) throw new Error(c.preset);
    return cameraPresetCommands(preset, clip, c.playhead ?? 0, sequence);
  }
  const preset = ANIMATION_PRESETS.find((p) => p.id === c.preset);
  if (!preset) throw new Error(c.preset);
  return presetCommands(clip, preset, sequence, { playhead: c.playhead });
}

function reference() {
  const random = seeded(11);
  return {
    note: "Généré par ui/src/project/presetsReference.test.ts, relu par crates/ai (0.6-E). Ne pas éditer à la main.",
    seeded_11: [random(), random(), random()],
    sequence,
    cases: CASES.map((c) => ({ ...c, commands: commandsOf(c) })),
  };
}

describe("préréglages : valeurs de référence communes avec Bob (Rust)", () => {
  it("donne exactement presets/reference.json", async () => {
    await expect(`${JSON.stringify(reference(), null, 1)}\n`).toMatchFileSnapshot(
      "../../../presets/reference.json",
    );
  });
});
