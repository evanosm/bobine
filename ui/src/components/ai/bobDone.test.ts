import { beforeEach, describe, expect, it, vi } from "vitest";

const { run, undo } = vi.hoisted(() => ({
  run: vi.fn(async (..._args: unknown[]) => true),
  undo: vi.fn(async () => {}),
}));
vi.mock("../../project/dispatch", () => ({ run, undo }));

import type { Command_Deserialize, PreviewDiff, Project } from "../../bindings";
import { projectStore } from "../../project/useProject";
import {
  applyAgentProposal,
  askAgain,
  bobDoneStore,
  bobLastStepStore,
  dismissBobDone,
  LEAVE_MS,
  undoBobDone,
} from "./bobDone";

const list = [
  { type: "DeleteClips", clips: ["a"], ripple: false },
] as unknown as Command_Deserialize[];
const diff = {
  added: [],
  modified: ["b"],
  removed: ["a"],
  duration_before: 705_600_000 * 10,
  duration_after: 705_600_000 * 4,
} as unknown as PreviewDiff;

/** Un projet publié par le moteur : de nouvelles séquences à chaque changement. */
function publish(): void {
  projectStore.set({ project: { sequences: [] } as unknown as Project, status: null });
}

function apply(onStatus = vi.fn(), reformulate = vi.fn()) {
  return applyAgentProposal({
    messageId: "m1",
    label: "Retirer l'intro",
    list,
    diff,
    cost: "5 crédits",
    onStatus,
    reformulate,
  });
}

describe("proposition de Bob appliquée d'office", () => {
  beforeEach(async () => {
    vi.useRealTimers();
    run.mockClear();
    undo.mockClear();
    // Remet à zéro une barre laissée par un test précédent.
    bobDoneStore.set(null);
    bobLastStepStore.set(null);
    publish();
  });

  it("s'applique tout de suite en une transaction et montre la barre « fait »", async () => {
    const onStatus = vi.fn();
    expect(await apply(onStatus)).toBe(true);
    expect(run).toHaveBeenCalledTimes(1);
    expect(run).toHaveBeenCalledWith("Retirer l'intro", list, undefined, "ai", true);
    expect(onStatus).toHaveBeenCalledWith("applied");
    expect(bobDoneStore.get()).toMatchObject({
      messageId: "m1",
      state: "applied",
      gainSeconds: 6,
      cost: "5 crédits",
      leaving: false,
    });
    expect(bobLastStepStore.get()).toBe("m1");
  });

  it("« Annuler » défait ce pas, le dit et passe le message à « annulée »", async () => {
    const onStatus = vi.fn();
    await apply(onStatus);
    publish(); // la transaction de Bob arrive : ce n'est pas un geste de l'utilisateur
    expect(bobDoneStore.get()?.leaving).toBe(false);
    expect(await undoBobDone()).toBe(true);
    expect(undo).toHaveBeenCalledTimes(1);
    expect(onStatus).toHaveBeenLastCalledWith("cancelled");
    expect(bobDoneStore.get()?.state).toBe("undone");
    expect(bobLastStepStore.get()).toBeNull();
    // Une seule fois : il n'y a plus rien de Bob à défaire.
    expect(await undoBobDone()).toBe(false);
    expect(undo).toHaveBeenCalledTimes(1);
  });

  it("« Redemander autrement » défait le pas et rouvre la demande", async () => {
    const reformulate = vi.fn();
    await apply(vi.fn(), reformulate);
    await askAgain();
    expect(undo).toHaveBeenCalledTimes(1);
    expect(reformulate).toHaveBeenCalledTimes(1);
  });

  it("s'efface quand l'utilisateur continue à monter, et son pas n'est plus annulable", async () => {
    await apply();
    publish(); // notre transaction
    publish(); // un geste de l'utilisateur
    expect(bobDoneStore.get()?.leaving).toBe(true);
    expect(bobLastStepStore.get()).toBeNull();
    expect(await undoBobDone()).toBe(false);
    expect(undo).not.toHaveBeenCalled();
  });

  it("se retire après sa sortie, le pas restant annulable depuis la conversation", async () => {
    vi.useFakeTimers();
    await apply();
    dismissBobDone();
    vi.advanceTimersByTime(LEAVE_MS);
    expect(bobDoneStore.get()).toBeNull();
    expect(bobLastStepStore.get()).toBe("m1");
  });

  it("ne montre rien si le moteur refuse la transaction", async () => {
    run.mockResolvedValueOnce(false);
    const onStatus = vi.fn();
    expect(await apply(onStatus)).toBe(false);
    expect(bobDoneStore.get()).toBeNull();
    expect(onStatus).not.toHaveBeenCalled();
  });
});
