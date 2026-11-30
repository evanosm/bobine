import { describe, expect, it } from "vitest";
import type { Clip, Sequence } from "../bindings";
import { FLICKS_PER_SECOND } from "../time";
import { followFrameAt, followSpace, maskParentCommand, type Space } from "./masks";
import { IDENTITY } from "./parenting";

const S = FLICKS_PER_SECOND;

function nul(id: string, parent: string | null): Clip {
  return {
    id,
    source: { type: "null" },
    link: null,
    timeline_start: 0,
    source_in: 0,
    duration: 10 * S,
    enabled: true,
    audio_stream: 0,
    props: {
      volume_db: { type: "static", value: 0 },
      opacity: { type: "static", value: 1 },
      transform: {
        position: { type: "static", value: { x: 100, y: 50 } },
        scale: { type: "static", value: 2 },
        rotation: { type: "static", value: 90 },
      },
      parent,
    },
  } as Clip;
}

/**
 * Même scène que `the_followed_frame_matches_the_viewer_reference_values`
 * (`crates/core/tests/masks.rs`) : un nul en (100, 50), échelle 2, tourné de 90°, enfant d'un
 * nul pareil ; mêmes valeurs de référence des deux côtés.
 */
function scene(): Sequence {
  const parent = nul("p", null);
  parent.props.transform.position = { type: "static", value: { x: 10, y: 0 } };
  parent.props.transform.scale = { type: "static", value: 1 };
  parent.props.transform.rotation = { type: "static", value: 0 };
  return {
    id: "s",
    name: "S",
    width: 1920,
    height: 1080,
    fps: { num: 30, den: 1 },
    sample_rate: 48000,
    auto_settings: false,
    tracks: [
      {
        id: "v1",
        kind: "video",
        name: "V1",
        muted: false,
        solo: false,
        locked: false,
        volume_db: 0,
        pan: 0,
        clips: [nul("n", "p"), parent],
        transitions: [],
      },
    ],
  } as unknown as Sequence;
}

const identitySpace: Space = { toScreen: (p) => p, fromScreen: (p) => p };

describe("masque qui suit un nul (miroir de masks::follow_frame)", () => {
  it("un point du masque passe par le repère du nul puis par ses parents", () => {
    const frame = followFrameAt(scene(), "n", 0, IDENTITY);
    expect(frame).not.toBeNull();
    const space = followSpace(frame ?? IDENTITY, identitySpace);
    // (10, 0) : ×2, tourné de 90° → (0, 20), + (100, 50) → (100, 70), + parent (10, 0).
    const p = space.toScreen({ x: 10, y: 0 });
    expect(p.x).toBeCloseTo(110, 4);
    expect(p.y).toBeCloseTo(70, 4);
    const back = space.fromScreen(p);
    expect(back.x).toBeCloseTo(10, 4);
    expect(back.y).toBeCloseTo(0, 4);
  });

  it("un clip disparu ne donne pas de repère ; lier passe par SetMaskParent", () => {
    expect(followFrameAt(scene(), "absent", 0, IDENTITY)).toBeNull();
    expect(maskParentCommand("c", "m", "n", 5)).toEqual({
      type: "SetMaskParent",
      clip: "c",
      mask: "m",
      parent: "n",
      at: 5,
    });
  });
});
