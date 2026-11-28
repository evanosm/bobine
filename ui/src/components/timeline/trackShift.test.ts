import { describe, expect, it } from "vitest";
import type { Clip, Sequence, Track } from "../../bindings";
import { clip, project, s, track } from "../../project/fixtures.test-utils";
import type { Row } from "./geometry";
import { moveCommands, trackShift } from "./trackShift";

const linked = (c: Clip, link: string): Clip => ({ ...c, link });
const rowsOf = (tracks: Track[]): Row[] =>
  tracks.map((t, i) => ({ track: t, top: i * 40, height: 40, lanes: [] }));
function build(tracks: Track[]): { seq: Sequence; rows: Row[] } {
  const seq = project(tracks).sequences[0];
  if (!seq) throw new Error("fixture");
  return { seq, rows: rowsOf(seq.tracks) };
}

describe("glisser vertical d'une sélection", () => {
  it("deux clips sélectionnés descendent ensemble d'une piste", () => {
    const { seq, rows } = build([
      track("v1", "video", [clip("a", "m", 0, 2)]),
      track("v2", "video", [clip("b", "m", 3, 2)]),
      track("v3", "video"),
    ]);
    const shift = trackShift(seq, rows, ["a", "b"], "v1", "v2");
    expect(shift.targets.get("a")).toBe("v2");
    expect(shift.targets.get("b")).toBe("v3");
    const commands = moveCommands(seq, ["a", "b"], 0, shift.targets);
    expect(commands.map((c) => [c.clip, c.track])).toEqual([
      ["a", "v2"],
      ["b", "v3"],
    ]);
  });

  it("un son lié suit sa vidéo sur sa propre piste", () => {
    const { seq, rows } = build([
      track("v1", "video"),
      track("v2", "video", [linked(clip("v", "m", 1, 2), "L")]),
      track("a1", "audio", [linked(clip("au", "m", 1, 2), "L")]),
      track("a2", "audio"),
    ]);
    // Le son est déjà sur la première piste son : monter est borné, rien ne bouge.
    expect(trackShift(seq, rows, ["v", "au"], "v2", "v1").targets.size).toBe(0);
    const down = build([
      track("v1", "video", [linked(clip("v", "m", 1, 2), "L")]),
      track("v2", "video"),
      track("a1", "audio", [linked(clip("au", "m", 1, 2), "L")]),
      track("a2", "audio"),
    ]);
    const moved = trackShift(down.seq, down.rows, ["v", "au"], "v1", "v2");
    expect(moved.targets.get("v")).toBe("v2");
    expect(moved.targets.get("au")).toBe("a2");
    // Un seul groupe lié : le temps part avec le représentant, le partenaire change de piste à place égale.
    const commands = moveCommands(down.seq, ["v", "au"], s(1), moved.targets);
    expect(commands).toEqual([
      { type: "MoveClip", clip: "v", track: "v2", at: s(2) },
      { type: "MoveClip", clip: "au", track: "a2", at: s(2) },
    ]);
  });

  it("le décalage s'arrête quand une piste manque en bas", () => {
    const { seq, rows } = build([
      track("v1", "video", [clip("a", "m", 0, 2)]),
      track("v2", "video", [clip("b", "m", 3, 2)]),
    ]);
    // Voulu : 1 piste de plus que possible pour b ; a ET b restent à 0 (b est déjà en bas).
    const shift = trackShift(seq, rows, ["a", "b"], "v1", "v2");
    expect(shift.rows).toBe(0);
    expect(shift.targets.size).toBe(0);
  });

  it("une piste verrouillée n'est jamais touchée", () => {
    const locked = { ...track("v2", "video"), locked: true };
    const { seq, rows } = build([track("v1", "video", [clip("a", "m", 0, 2)]), locked]);
    expect(trackShift(seq, rows, ["a"], "v1", "v2").targets.size).toBe(0);
  });

  it("un clip vidéo ne change jamais de piste audio", () => {
    const { seq, rows } = build([
      track("v1", "video", [clip("a", "m", 0, 2)]),
      track("a1", "audio"),
    ]);
    expect(trackShift(seq, rows, ["a"], "v1", "a1").targets.size).toBe(0);
  });

  it("un enfant d'un groupe déplacé n'est pas déplacé deux fois", () => {
    const group: Clip = {
      ...clip("g", "m", 0, 4),
      source: { type: "group" } as unknown as Clip["source"],
    };
    const child: Clip = {
      ...clip("c", "m", 1, 1),
      props: { ...clip("c", "m", 1, 1).props, parent: "g" },
    };
    const { seq } = build([track("v1", "video", [group]), track("v2", "video", [child])]);
    const commands = moveCommands(seq, ["g", "c"], s(1), new Map());
    expect(commands.map((c) => c.clip)).toEqual(["g"]);
  });
});
