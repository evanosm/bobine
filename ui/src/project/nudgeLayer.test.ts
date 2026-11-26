import { describe, expect, it } from "vitest";
import type { Sequence } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import { nudgeLayerCommands } from "./nudgeLayer";

const clip = (id: string, position: unknown) => ({
  id,
  timeline_start: 0,
  duration: 10 * FLICKS_PER_SECOND,
  props: { transform: { position, scale: { type: "static", value: 1 } } },
});

const sequence = (tracks: unknown[]) =>
  ({ fps: { num: 30, den: 1 }, tracks }) as unknown as Sequence;

describe("décaler un calque au clavier", () => {
  it("décale la position fixe du calque sélectionné", () => {
    const seq = sequence([
      {
        kind: "video",
        locked: false,
        clips: [clip("a", { type: "static", value: { x: 10, y: 20 } })],
      },
    ]);
    expect(nudgeLayerCommands(seq, ["a"], 0, 1, -10)).toEqual([
      { type: "SetClipProp", clip: "a", prop: "position", value: { x: 11, y: 10 } },
    ]);
  });

  it("pose une keyframe à l'instant courant quand la position est animée", () => {
    const keyed = {
      type: "keyframed",
      value: [
        { time: 0, value: { x: 0, y: 0 }, easing: { type: "linear" } },
        { time: 2 * FLICKS_PER_SECOND, value: { x: 100, y: 0 }, easing: { type: "linear" } },
      ],
    };
    const seq = sequence([{ kind: "video", locked: false, clips: [clip("a", keyed)] }]);
    const [command] = nudgeLayerCommands(seq, ["a"], 1, 0, 1);
    expect(command).toMatchObject({
      type: "SetKeyframe",
      time: FLICKS_PER_SECOND,
      value: { x: 50, y: 1 },
      easing: null,
    });
  });

  it("ignore les pistes son et les pistes verrouillées", () => {
    const fixed = { type: "static", value: { x: 0, y: 0 } };
    const seq = sequence([
      { kind: "audio", locked: false, clips: [clip("son", fixed)] },
      { kind: "video", locked: true, clips: [clip("fige", fixed)] },
    ]);
    expect(nudgeLayerCommands(seq, ["son", "fige"], 0, 1, 0)).toEqual([]);
  });
});
