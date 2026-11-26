import { describe, expect, it } from "vitest";
import type { AddClip, Sequence } from "../bindings";
import { adjacentMarker, extendEditCommand, markerAnchorFor } from "./editing";
import { clip, project, s, track } from "./fixtures.test-utils";
import { placeMediaEdit } from "./placement";
import { targetCut } from "./retouch";

function sequenceOf(clips: ReturnType<typeof clip>[], markers: number[] = []): Sequence {
  const seq = project([track("v1", "video", clips)]).sequences[0] as Sequence;
  return {
    ...seq,
    markers: markers.map((time, i) => ({
      id: `mk${i}`,
      time: s(time),
      duration: 0,
      label: "",
      color: "red",
      resolved: false,
    })),
  } as Sequence;
}

describe("marqueurs (audit P2-5)", () => {
  const seq = sequenceOf([], [2, 8, 5]);
  it("Maj+M va au marqueur suivant, dans l'ordre du temps", () => {
    expect(adjacentMarker(seq, 0, 1)?.seconds).toBe(2);
    expect(adjacentMarker(seq, 2, 1)?.seconds).toBe(5);
    expect(adjacentMarker(seq, 8, 1)).toBeNull();
  });
  it("Ctrl/Cmd+Maj+M revient au précédent", () => {
    expect(adjacentMarker(seq, 6, -1)?.seconds).toBe(5);
    expect(adjacentMarker(seq, 2, -1)).toBeNull();
  });
});

describe("M : à quoi s'attache le marqueur (2026-11-26)", () => {
  const linked = (c: ReturnType<typeof clip>, link: string) => ({ ...c, link });
  const seq = project([
    track("v1", "video", [linked(clip("v", "m", 0, 4), "l"), clip("w", "m", 6, 2)]),
    track("a1", "audio", [linked(clip("v.a1", "m", 0, 4), "l")]),
  ]).sequences[0] as Sequence;

  it("au clip sélectionné, un seul pour un groupe lié (vidéo et son)", () => {
    expect(markerAnchorFor(seq, { clips: ["v", "v.a1"] }, s(1))).toEqual({
      kind: "clip",
      clip: "v",
      source_time: 0,
    });
  });
  it("au son seul s'il est seul sélectionné", () => {
    expect(markerAnchorFor(seq, { clips: ["v.a1"] }, s(1))).toMatchObject({ clip: "v.a1" });
  });
  it("au clip sélectionné sous la tête de lecture quand il y en a plusieurs", () => {
    expect(markerAnchorFor(seq, { clips: ["v", "v.a1", "w"] }, s(7))).toMatchObject({
      clip: "w",
    });
  });
  it("sans sélection, au clip sous la tête de lecture (vidéo d'abord), sinon à la règle", () => {
    expect(markerAnchorFor(seq, { clips: [] }, s(1))).toMatchObject({ clip: "v" });
    expect(markerAnchorFor(seq, { clips: [] }, s(7))).toMatchObject({ clip: "w" });
    expect(markerAnchorFor(seq, { clips: [] }, s(5))).toEqual({ kind: "sequence" });
  });
});

describe("E : étendre la coupe jusqu'à la tête (audit P2-4)", () => {
  it("amène le bord le plus proche du clip sélectionné à la tête, sans décaler la suite", () => {
    const seq = sequenceOf([clip("a", "m", 0, 4)]);
    expect(extendEditCommand(seq, ["a"], s(5))).toEqual({
      type: "TrimClip",
      clip: "a",
      edge: "end",
      delta: s(1),
      ripple: false,
    });
    expect(extendEditCommand(seq, ["a"], s(1))?.edge).toBe("start");
  });
  it("ne fait rien sans clip sélectionné", () => {
    expect(extendEditCommand(sequenceOf([clip("a", "m", 0, 4)]), [], s(5))).toBeNull();
  });
});

describe("transition au clic (audit P1-2)", () => {
  const seq = sequenceOf([clip("a", "m", 0, 4), clip("b", "m", 4, 4), clip("c", "m", 8, 4)]);
  it("vise la coupe du clip sélectionné plutôt que la plus proche de la tête", () => {
    expect(targetCut(seq, ["b"], 0)?.at).toBe(8);
    expect(targetCut(seq, ["c"], 0)?.at).toBe(8);
  });
  it("sans sélection, la coupe la plus proche de la tête", () => {
    expect(targetCut(seq, [], 3.5)?.at).toBe(4);
  });
});

describe("insérer ou remplacer au dépôt (audit P1-1)", () => {
  let n = 0;
  const ids = () => `id${++n}`;
  it("pose les médias bout à bout en insertion, sur la piste survolée", () => {
    const p = project([track("v1", "video", [clip("x", "m", 0, 10)]), track("a1", "audio")]);
    const placed = placeMediaEdit(p, ["m", "m"], s(4), "insert", ids, "v1");
    const adds = placed.commands.filter(
      (c): c is AddClip & { type: "AddClip" } => c.type === "AddClip",
    );
    expect(adds.map((c) => [c.track, c.at, c.mode])).toEqual([
      ["v1", s(4), "insert"],
      ["v1", s(14), "insert"],
    ]);
    // Les pistes audio manquantes ne sont créées qu'une fois.
    expect(placed.commands.filter((c) => c.type === "AddTrack").length).toBeLessThanOrEqual(1);
  });
  it("en remplacement, le mode est « overwrite »", () => {
    const p = project([track("v1", "video", [clip("x", "m", 0, 10)]), track("a1", "audio")]);
    const placed = placeMediaEdit(p, ["m"], s(2), "overwrite", ids, "v1");
    expect(placed.commands.some((c) => c.type === "AddClip" && c.mode === "overwrite")).toBe(true);
  });
});
