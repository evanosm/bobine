import { beforeEach, describe, expect, it } from "vitest";
import { beginPluginTask, pluginTasksStore, setPluginTaskProgress } from "./pluginTasks";

describe("tâches natives des plugins", () => {
  beforeEach(() => pluginTasksStore.set([]));

  it("montre un calcul du début à la fin, avec sa progression bornée", () => {
    const end = beginPluginTask("genez.demo", "Démo");
    expect(pluginTasksStore.get()).toEqual([
      { extension: "genez.demo", plugin: "Démo", kind: "native", progress: 0 },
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

  it("garde un téléchargement de ressources à côté d'un calcul du même plugin, avec Annuler", () => {
    let cancelled = false;
    const endNative = beginPluginTask("genez.trackine", "Trackine");
    const endDownload = beginPluginTask("genez.trackine", "Trackine", "resources", () => {
      cancelled = true;
    });
    setPluginTaskProgress("genez.trackine", 0.5, "resources");
    const [native, download] = pluginTasksStore.get();
    expect(native?.progress).toBe(0);
    expect(download?.progress).toBe(0.5);
    download?.cancel?.();
    expect(cancelled).toBe(true);
    endDownload();
    expect(pluginTasksStore.get().map((t) => t.kind)).toEqual(["native"]);
    endNative();
  });
});
