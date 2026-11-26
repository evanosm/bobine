import { describe, expect, it, vi } from "vitest";

vi.mock("../../bindings", () => ({ commands: {}, events: {} }));

import { clip, project, track } from "../../project/fixtures.test-utils";
import { autoFormatChange } from "./autoFormat";

describe("« Automatique » rendu visible (V1)", () => {
  it("annonce le format pris sur le premier clip d'une séquence vide", () => {
    const before = project();
    const after = project([track("v1", "video", [clip("c1", "m", 0, 10)]), track("a1", "audio")]);
    const seq = after.sequences[0];
    if (seq) seq.fps = { num: 25, den: 1 };
    expect(autoFormatChange(before, after, "fr")).toEqual({
      format: "1080p",
      fps: "25",
      file: "interview.mp4",
    });
  });

  it("se tait si la séquence avait déjà des clips ou n'est pas en automatique", () => {
    const full = project([track("v1", "video", [clip("c1", "m", 0, 10)])]);
    const more = project([track("v1", "video", [clip("c1", "m", 0, 10), clip("c2", "m", 10, 5)])]);
    expect(autoFormatChange(full, more, "fr")).toBeNull();
    const manual = project();
    const seq = manual.sequences[0];
    if (seq) seq.auto_settings = false;
    expect(autoFormatChange(manual, full, "fr")).toBeNull();
  });
});
