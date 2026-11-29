import { describe, expect, it } from "vitest";
import type { Sequence } from "../bindings";
import { clip, project, s, track } from "./fixtures.test-utils";
import { pasteStart, pasteTargets } from "./pasteTracks";

function sequenceOf(tracks: ReturnType<typeof track>[]): Sequence {
  const sequence = project(tracks).sequences[0];
  if (!sequence) throw new Error("fixture");
  return sequence;
}

const ids = () => {
  let n = 0;
  return () => `new${++n}`;
};

describe("pistes où coller", () => {
  it("dans la même composition, chaque clip retrouve sa piste", () => {
    const seq = sequenceOf([track("v1", "video", [clip("a", "m", 0, 1)]), track("v2", "video")]);
    const { targets, commands } = pasteTargets(
      seq,
      [
        { id: "v2", kind: "video", order: 1 },
        { id: "v1", kind: "video", order: 0 },
      ],
      ids(),
    );
    expect(targets.get("v1")?.id).toBe("v1");
    expect(targets.get("v2")?.id).toBe("v2");
    expect(commands).toEqual([]);
  });

  it("dans une composition sans piste, crée une piste par piste copiée, dans le même ordre", () => {
    const { targets, commands } = pasteTargets(
      sequenceOf([]),
      [
        { id: "a1", kind: "audio", order: 2 },
        { id: "v2", kind: "video", order: 1 },
        { id: "v1", kind: "video", order: 0 },
      ],
      ids(),
    );
    expect(commands).toEqual([
      { type: "AddTrack", id: "new1", kind: "video", index: 0, name: null },
      { type: "AddTrack", id: "new2", kind: "video", index: 1, name: null },
      { type: "AddTrack", id: "new3", kind: "audio", index: null, name: null },
    ]);
    expect(targets.get("v1")?.id).toBe("new1");
    expect(targets.get("v2")?.id).toBe("new2");
    expect(targets.get("a1")?.id).toBe("new3");
  });

  it("dans une autre composition, deux pistes copiées ne tombent jamais sur la même piste", () => {
    const seq = sequenceOf([track("x1", "video"), track("y1", "audio")]);
    const { targets, commands } = pasteTargets(
      seq,
      [
        { id: "v1", kind: "video", order: 0 },
        { id: "v2", kind: "video", order: 1 },
      ],
      ids(),
    );
    expect(targets.get("v1")?.id).toBe("x1");
    // La vidéo en trop va sous les vidéos existantes, au-dessus de l'audio.
    expect(commands).toEqual([
      { type: "AddTrack", id: "new1", kind: "video", index: 1, name: null },
    ]);
    expect(targets.get("v2")?.id).toBe("new1");
  });

  it("ne colle jamais sur une piste verrouillée", () => {
    const locked = { ...track("v1", "video"), locked: true };
    const { targets, commands } = pasteTargets(
      sequenceOf([locked]),
      [{ id: "v1", kind: "video", order: 0 }],
      ids(),
    );
    expect(targets.get("v1")?.id).toBe("new1");
    expect(commands).toHaveLength(1);
  });
});

describe("piste visée et début du collage", () => {
  it("colle dans la piste visée, les autres pistes copiées dessous", () => {
    const seq = sequenceOf([track("v1", "video"), track("v2", "video"), track("v3", "video")]);
    const { targets } = pasteTargets(
      seq,
      [
        { id: "v1", kind: "video", order: 0 },
        { id: "v2", kind: "video", order: 1 },
      ],
      ids(),
      "v2",
    );
    expect(targets.get("v1")?.id).toBe("v2");
    expect(targets.get("v2")?.id).toBe("v3");
  });

  it("ne commence jamais au milieu d'un clip : le collage passe après lui", () => {
    const v1 = track("v1", "video", [clip("a", "m", 0, 4), clip("b", "m", 4, 2)]);
    // Tête de lecture à 1 s, au milieu de « a » : collage à 4 s, la fin de « a » (et le début de « b »).
    const at = pasteStart(s(1), [{ track: v1, offset: 0 }]);
    expect(at).toBe(s(4));
  });

  it("garde la tête de lecture quand elle tombe sur une limite ou dans le vide", () => {
    const v1 = track("v1", "video", [clip("a", "m", 0, 4)]);
    expect(pasteStart(s(4), [{ track: v1, offset: 0 }])).toBe(s(4));
    expect(pasteStart(s(1), [{ track: null, offset: 0 }])).toBe(s(1));
  });
});
