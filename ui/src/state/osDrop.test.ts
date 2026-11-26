import { afterEach, describe, expect, it, vi } from "vitest";
import { project } from "../project/fixtures.test-utils";
import { projectStore } from "../project/useProject";
import { whenMediaReady } from "./osDrop";

describe("fichiers déposés depuis l'OS sur la timeline", () => {
  afterEach(() => vi.useRealTimers());

  it("attendent que les médias importés arrivent dans le projet avant d'être posés", async () => {
    projectStore.set({ project: { ...project(), media: [] }, status: null });
    let resolved: string[] | null = null;
    const waiting = whenMediaReady(["m"]).then((ids) => {
      resolved = ids;
    });
    await Promise.resolve();
    expect(resolved).toBeNull();
    // L'événement `project-changed` arrive après la fin de l'import.
    projectStore.set({ project: project(), status: null });
    await waiting;
    expect(resolved).toEqual(["m"]);
  });

  it("abandonnent ceux qui n'arrivent pas, sans bloquer", async () => {
    vi.useFakeTimers();
    projectStore.set({ project: project(), status: null });
    const waiting = whenMediaReady(["m", "absent"], 1000);
    vi.advanceTimersByTime(1000);
    expect(await waiting).toEqual(["m"]);
  });
});
