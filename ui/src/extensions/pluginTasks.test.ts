import { beforeEach, describe, expect, it } from "vitest";
import { beginPluginTask, pluginTasksStore, setPluginTaskProgress } from "./pluginTasks";

describe("tâches natives des plugins", () => {
  beforeEach(() => pluginTasksStore.set([]));

  it("montre un calcul du début à la fin, avec sa progression bornée", () => {
    const end = beginPluginTask("genez.demo", "Démo");
    expect(pluginTasksStore.get()).toEqual([
      { extension: "genez.demo", plugin: "Démo", progress: 0 },
    ]);
    setPluginTaskProgress("genez.demo", 0.4);
    expect(pluginTasksStore.get()[0]?.progress).toBe(0.4);
    setPluginTaskProgress("genez.demo", 7);
    expect(pluginTasksStore.get()[0]?.progress).toBe(1);
    end();
    expect(pluginTasksStore.get()).toEqual([]);
  });

  it("ignore la progression d'un calcul qui n'est plus affiché", () => {
    setPluginTaskProgress("genez.autre", 0.5);
    expect(pluginTasksStore.get()).toEqual([]);
  });
});
