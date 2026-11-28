import { describe, expect, it } from "vitest";
import type { ExportStatus, ExportTask } from "../../bindings";
import { hasPending, justFinished, queueSummary, shouldCelebrate } from "./exportStore";

const task = (id: string, status: ExportStatus): ExportTask => ({
  id,
  label: id,
  path: `/${id}.mp4`,
  range: { start: 0, end: 705_600_000 },
  status,
});
const encoding = (progress: number): ExportStatus => ({
  state: "encoding",
  progress,
  eta_seconds: null,
  fps: 30,
});

describe("moment de plaisir n° 1 : fin d'export", () => {
  it("ne se joue pas quand il est désactivé, puis une seule fois par session", () => {
    expect(shouldCelebrate(false)).toBe(false);
    expect(shouldCelebrate(true)).toBe(true);
    expect(shouldCelebrate(true)).toBe(false);
  });
});

describe("file d'export", () => {
  it("résume la tâche en cours, son avancement et le nombre en attente", () => {
    const summary = queueSummary([
      task("a", { state: "done", path: "/a.mp4", seconds: 3 }),
      task("b", encoding(0.4)),
      task("c", { state: "waiting" }),
      task("d", { state: "waiting" }),
    ]);
    expect(summary.running?.id).toBe("b");
    expect(summary.progress).toBe(0.4);
    expect(summary.waiting).toBe(2);
  });

  it("ne montre rien quand la file est vide ou terminée", () => {
    expect(queueSummary([]).running).toBeNull();
    const finished = [task("a", { state: "cancelled" })];
    expect(hasPending(finished)).toBe(false);
    expect(hasPending([task("b", { state: "waiting" })])).toBe(true);
  });

  it("repère les tâches qui viennent de se terminer, une seule fois", () => {
    const before = [task("a", encoding(0.9)), task("b", { state: "waiting" })];
    const done: ExportStatus = { state: "done", path: "/a.mp4", seconds: 2 };
    const after = [task("a", done), task("b", encoding(0))];
    expect(justFinished(before, after).map((t) => t.id)).toEqual(["a"]);
    expect(justFinished(after, after)).toEqual([]);
  });
});
