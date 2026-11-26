import { describe, expect, it } from "vitest";
import type { Clip, Sequence } from "../../bindings";
import { secondsToFlicks } from "../../time";
import {
  anyClipMoved,
  GLIDE_MS,
  glidedStart,
  previousStart,
  SETTLE_MS,
  settleProgress,
  snapshotClips,
} from "./settle";

function clip(id: string, start: number, sourceIn: number, duration: number): Clip {
  return {
    id,
    source: { type: "media", id: "m1" },
    link: null,
    timeline_start: secondsToFlicks(start),
    source_in: secondsToFlicks(sourceIn),
    duration: secondsToFlicks(duration),
    enabled: true,
    audio_stream: 0,
    props: {
      volume_db: { type: "static", value: 0 },
      opacity: { type: "static", value: 1 },
      transform: {
        position: { type: "static", value: { x: 0, y: 0 } },
        scale: { type: "static", value: 1 },
        rotation: { type: "static", value: 0 },
      },
    },
  };
}

describe("ressort de la suppression des silences (moment n° 3)", () => {
  it("part de 0, ne dépasse jamais 1 (aucun rebond) et finit à 300 ms", () => {
    expect(settleProgress(0)).toBe(0);
    let last = 0;
    for (let t = 10; t <= SETTLE_MS; t += 10) {
      const p = settleProgress(t);
      expect(p).toBeGreaterThanOrEqual(last);
      expect(p).toBeLessThanOrEqual(1);
      last = p;
    }
    expect(settleProgress(SETTLE_MS)).toBe(1);
    expect(settleProgress(SETTLE_MS - 1)).toBeGreaterThan(0.99);
  });

  it("retrouve l'ancienne place d'un morceau coupé par son point d'entrée source", () => {
    // Avant : un clip de 10 s posé à 0 s. Après : le morceau source 6-10 s a glissé à 4 s.
    const before = [{ track: "v1", media: "m1", sourceIn: 0, duration: 10, start: 0 }];
    const piece = clip("c1.a1", 4, 6, 4);
    expect(previousStart(piece, "v1", before)).toBeCloseTo(6);
    expect(previousStart(piece, "v2", before)).toBeNull();
  });
});

describe("les clips glissent vers leur nouvelle place (audit du 2026-11-24, fluidité)", () => {
  const seq = (clips: Clip[]) =>
    ({
      tracks: [{ id: "v1", kind: "video", clips }],
    }) as unknown as Sequence;

  it("un clip décalé par un ripple glisse depuis son ancienne place, en 200 ms", () => {
    const before = snapshotClips(seq([clip("a", 0, 0, 4), clip("b", 6, 0, 3)]));
    const after = clip("b", 4, 0, 3);
    expect(previousStart(after, "v1", before)).toBe(6);
    expect(glidedStart(after, "v1", { before, progress: 0 })).toBe(6);
    expect(glidedStart(after, "v1", { before, progress: 0.5 })).toBe(5);
    expect(glidedStart(after, "v1", { before, progress: 1 })).toBe(4);
    expect(settleProgress(GLIDE_MS, GLIDE_MS)).toBe(1);
  });

  it("un clip rogné à la main ne glisse pas (il est déjà sous le pointeur)", () => {
    const before = snapshotClips(seq([clip("a", 0, 0, 4)]));
    expect(previousStart(clip("a", 1, 1, 3), "v1", before)).toBeNull();
  });

  it("repart de la place AFFICHÉE quand un changement arrive pendant un glissement", () => {
    const shown = () => 5.5;
    const before = snapshotClips(seq([clip("b", 6, 0, 3)]), shown);
    expect(previousStart(clip("b", 4, 0, 3), "v1", before)).toBe(5.5);
  });

  it("ne lance rien si aucun clip n'a bougé", () => {
    const before = snapshotClips(seq([clip("a", 0, 0, 4)]));
    expect(anyClipMoved(before, seq([clip("a", 0, 0, 4)]))).toBe(false);
    expect(anyClipMoved(before, seq([clip("a", 2, 0, 4)]))).toBe(true);
  });
});
