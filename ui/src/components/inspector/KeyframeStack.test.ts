import { describe, expect, it } from "vitest";
import type { AppliedRow } from "./appliedRows";
import { describeRow } from "./KeyframeStack";

const t = (key: string) => key;
const row: AppliedRow = {
  id: "motion:scale",
  clips: ["c"],
  pending: false,
  kind: "motion",
  prop: "scale",
  points: 2,
};

describe("lignes « Appliqué »", () => {
  it("nomme le scale d'une caméra « Zoom » et celui d'un calque « Taille »", () => {
    expect(describeRow(row, t, "fr", true).title).toBe("inspector.camera.zoom");
    expect(describeRow(row, t, "fr").title).toBe("inspector.stack.props.scale");
  });
});
