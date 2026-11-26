import { createStore } from "../lib/store";

/**
 * Calculs natifs des plugins en cours (lot P4), montrés comme une tâche de fond dans la barre du
 * haut, comme la file d'export. Un seul appel natif à la fois par plugin (l'app répond `busy`
 * sinon) : la tâche est indexée par l'id du plugin.
 */
export type PluginTask = { extension: string; plugin: string; progress: number };

export const pluginTasksStore = createStore<PluginTask[]>([]);

/** Un appel commence : tâche à 0 %. Renvoie de quoi la retirer quand il se termine. */
export function beginPluginTask(extension: string, plugin: string): () => void {
  pluginTasksStore.set((tasks) => [
    ...tasks.filter((t) => t.extension !== extension),
    { extension, plugin, progress: 0 },
  ]);
  return () => pluginTasksStore.set((tasks) => tasks.filter((t) => t.extension !== extension));
}

/** Progression reçue de l'app (`ExtensionNativeProgress`), entre 0 et 1. */
export function setPluginTaskProgress(extension: string, value: number | null): void {
  const progress = Math.min(Math.max(value ?? 0, 0), 1);
  pluginTasksStore.set((tasks) =>
    tasks.some((t) => t.extension === extension)
      ? tasks.map((t) => (t.extension === extension ? { ...t, progress } : t))
      : tasks,
  );
}
