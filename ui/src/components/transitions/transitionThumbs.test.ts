import { describe, expect, it } from "vitest";
import { clip, project, s, track } from "../../project/fixtures.test-utils";
import { playheadStore } from "../../project/playhead";
import { TRANSITION_KINDS } from "../../project/retouch";
import { activeSequence } from "../../project/useProject";
import { transitionThumbPlan } from "./TransitionsPanel";

function sequenceOf(tracks: Parameters<typeof project>[0]) {
  const p = project(tracks);
  const sequence = activeSequence(p);
  if (!sequence) throw new Error("séquence");
  return { p, sequence };
}

describe("vignettes du tiroir Transitions (Scène 0.6.1)", () => {
  it("chaque transition posée sur la coupe visée, l'image rendue sur la coupe", () => {
    const { p, sequence } = sequenceOf([
      track("v1", "video", [clip("a", "m", 0, 4), clip("b", "m", 4, 4)]),
    ]);
    playheadStore.set({ ...playheadStore.get(), seconds: 3 });
    const plan = transitionThumbPlan(p, sequence);
    expect(plan?.thumbs).toHaveLength(TRANSITION_KINDS.length);
    for (const thumb of plan?.thumbs ?? []) {
      expect(thumb.variant.times).toEqual([s(4)]);
      expect(thumb.variant.commands[0]).toMatchObject({ type: "AddTransition", clip: "a" });
    }
  });

  it("sans coupe vidéo, pas de planche : les vignettes gardent leur schéma", () => {
    const { p, sequence } = sequenceOf([track("v1", "video", [clip("a", "m", 0, 4)])]);
    expect(transitionThumbPlan(p, sequence)).toBeNull();
  });
});
