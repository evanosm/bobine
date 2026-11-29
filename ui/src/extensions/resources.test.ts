import { beforeEach, describe, expect, it } from "vitest";
import type { ResourceState, ResourcesView } from "../bindings";
import { CallError, checkPermission } from "./protocol";
import {
  askConsent,
  checkResourceIds,
  consentStore,
  fetchResources,
  REASK_AFTER_MS,
  type ResourceDeps,
  resetRefusals,
} from "./resources";

const item = (id: string, state: ResourceState["state"], downloaded = 0): ResourceState => ({
  id,
  path: `${id}/model.onnx`,
  size: 1000,
  state,
  downloaded,
  error: null,
});

/** Un faux Rust : accord gardé, téléchargement qui rend tout prêt. */
function fake(items: ResourceState[], answers: boolean[]) {
  let consented = false;
  const calls: string[] = [];
  let clock = 0;
  const view = (): ResourcesView => ({ items, consented, key: "k1" });
  const deps: ResourceDeps = {
    status: async () => {
      calls.push("status");
      return view();
    },
    consent: async (_, key) => {
      calls.push(`consent:${key}`);
      consented = true;
    },
    fetch: async () => {
      calls.push("fetch");
      items = items.map((i) => ({ ...i, state: "ready", downloaded: i.size }));
      return view();
    },
    ask: async () => {
      calls.push("ask");
      return answers.shift() ?? false;
    },
    now: () => clock,
  };
  return { deps, calls, tick: (ms: number) => (clock += ms) };
}

describe("ressources des plugins (pont)", () => {
  beforeEach(() => resetRefusals());

  it("demande l'accord une fois, puis télécharge et rend l'état prêt", async () => {
    const f = fake([item("edgetam", "missing"), item("xfeat", "ready", 1000)], [true]);
    const result = await fetchResources(f.deps, "genez.trackine", "Trackine", null);
    expect(result.every((r) => r.state === "ready")).toBe(true);
    expect(f.calls).toEqual(["status", "ask", "consent:k1", "fetch"]);
    // Accord gardé : la demande suivante ne repose pas la question.
    await fetchResources(f.deps, "genez.trackine", "Trackine", null);
    expect(f.calls.filter((c) => c === "ask")).toHaveLength(1);
  });

  it("ne télécharge rien quand tout est déjà prêt", async () => {
    const f = fake([item("xfeat", "ready", 1000)], []);
    await fetchResources(f.deps, "genez.trackine", "Trackine", ["xfeat"]);
    expect(f.calls).toEqual(["status"]);
  });

  it("rend refused au plugin si l'utilisateur refuse, sans redemander tout de suite", async () => {
    const f = fake([item("edgetam", "missing")], [false, true]);
    await expect(fetchResources(f.deps, "genez.trackine", "Trackine", null)).rejects.toMatchObject({
      code: "refused",
    });
    // Un plugin qui reboucle aussitôt n'ouvre pas un nouveau dialog.
    await expect(fetchResources(f.deps, "genez.trackine", "Trackine", null)).rejects.toBeInstanceOf(
      CallError,
    );
    expect(f.calls.filter((c) => c === "ask")).toHaveLength(1);
    expect(f.calls).not.toContain("fetch");
    // Plus tard (nouveau geste de l'utilisateur), la question revient.
    f.tick(REASK_AFTER_MS);
    await fetchResources(f.deps, "genez.trackine", "Trackine", null);
    expect(f.calls).toContain("fetch");
  });

  it("vérifie les ids demandés et n'exige aucune permission", () => {
    expect(checkResourceIds(undefined)).toBeNull();
    expect(checkResourceIds({})).toBeNull();
    expect(checkResourceIds({ ids: ["edgetam", "onnxruntime"] })).toEqual([
      "edgetam",
      "onnxruntime",
    ]);
    for (const bad of [{ ids: "edgetam" }, { ids: ["../x"] }, { ids: [1] }, 3]) {
      expect(() => checkResourceIds(bad)).toThrow(CallError);
    }
    for (const method of ["resources.status", "resources.fetch", "resources.remove"]) {
      expect(checkPermission(method, [])).toBe(method);
    }
  });

  it("montre une demande d'accord à la fois, les suivantes attendent", async () => {
    consentStore.set(null);
    const first = askConsent("Trackine", [item("edgetam", "missing", 400)]);
    const second = askConsent("Scaline", [item("rife", "missing")]);
    expect(consentStore.get()?.plugin).toBe("Trackine");
    expect(consentStore.get()?.total).toBe(600);
    consentStore.get()?.answer(true);
    expect(await first).toBe(true);
    expect(consentStore.get()?.plugin).toBe("Scaline");
    consentStore.get()?.answer(false);
    expect(await second).toBe(false);
    expect(consentStore.get()).toBeNull();
  });
});
