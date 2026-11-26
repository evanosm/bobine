import { describe, expect, it } from "vitest";
import type { Sequence } from "../../bindings";
import { clip, project, s, track } from "../../project/fixtures.test-utils";
import {
  clampMove,
  clampRoll,
  clampSlide,
  clampSlip,
  clampTrimToNeighbors,
  freeRoom,
} from "./gestureBounds";

/** Piste v1 : A [0, 4], B [6, 10] ; média de 10 s. */
function sequence(): Sequence {
  const a = clip("a", "m", 0, 4);
  const b = clip("b", "m", 6, 4);
  const seq = project([track("v1", "video", [a, b])]).sequences[0];
  if (!seq) throw new Error("fixture");
  return seq;
}
const tenSeconds = () => 10;
const frame = 1 / 30;

describe("bornes des gestes de la timeline", () => {
  it("un clip glissé sur son voisin vient se coller contre lui", () => {
    const seq = sequence();
    const a = seq.tracks[0]?.clips[0];
    if (!a) throw new Error("fixture");
    // A voudrait avancer de 3 s (finir à 7 s, sur B) : il s'arrête à 6 s.
    expect(clampMove(seq, [{ clip: a, track: "v1" }], 3)).toBeCloseTo(2);
    // Dans la place libre, rien ne change.
    expect(clampMove(seq, [{ clip: a, track: "v1" }], 1)).toBe(1);
  });

  it("un trim simple s'arrête contre le voisin", () => {
    const seq = sequence();
    expect(clampTrimToNeighbors(seq, ["a"], "end", 5)).toBeCloseTo(2);
    expect(clampTrimToNeighbors(seq, ["b"], "start", -5)).toBeCloseTo(-2);
    expect(freeRoom(seq, ["a"]).before).toBe(0);
  });

  it("le roll garde une image à chaque clip et reste dans le média", () => {
    const left = clip("l", "m", 0, 4);
    const right = { ...clip("r", "m", 4, 4), source_in: s(4) };
    // Le clip de gauche n'a que 6 s de média après lui ; celui de droite 4 s avant.
    expect(clampRoll(left, right, 9, frame, tenSeconds)).toBeCloseTo(4 - frame);
    expect(clampRoll(left, right, -9, frame, tenSeconds)).toBeCloseTo(-(4 - frame));
  });

  it("le slip ne sort pas du média", () => {
    const c = { ...clip("c", "m", 0, 4), source_in: s(2) };
    expect(clampSlip(c, -5, tenSeconds)).toBeCloseTo(-2);
    expect(clampSlip(c, 9, tenSeconds)).toBeCloseTo(4);
  });

  it("le slide sans voisin collé n'avance que dans la place libre", () => {
    const seq = sequence();
    const b = seq.tracks[0]?.clips[1];
    if (!b) throw new Error("fixture");
    expect(clampSlide(seq, b, -5, frame, tenSeconds)).toBeCloseTo(-2);
  });
});
