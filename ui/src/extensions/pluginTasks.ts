import { createStore } from "../lib/store";

/**
 * Calculs natifs des plugins en cours (lot P4) et téléchargements de leurs ressources (0.6.6-R),
 * montrés comme une tâche de fond dans la barre du haut, comme la file d'export. Un seul appel
 * natif et un seul téléchargement à la fois par plugin (l'app répond `busy` sinon) : la tâche est
 * indexée par l'id du plugin et sa sorte. Un rendu cloud (`cloud`) y figure jusqu'à son import.
 * L'envoi d'un export à partager (`share`, `components/share`) y passe aussi, nommé par le fichier.
 */
export type PluginTaskKind = "native" | "resources" | "cloud" | "share";

export type PluginTask = {
  extension: string;
  plugin: string;
  kind: PluginTaskKind;
  progress: number;
  /** Bouton Annuler de la barre du haut, s'il y en a un. */
  cancel?: () => void;
};

export const pluginTasksStore = createStore<PluginTask[]>([]);

const same = (t: PluginTask, extension: string, kind: PluginTaskKind) =>
  t.extension === extension && t.kind === kind;

/** Un appel commence : tâche à 0 %. Renvoie de quoi la retirer quand il se termine. */
export function beginPluginTask(
  extension: string,
  plugin: string,
  kind: PluginTaskKind = "native",
  cancel?: () => void,
): () => void {
  const task: PluginTask = { extension, plugin, kind, progress: 0, ...(cancel ? { cancel } : {}) };
  pluginTasksStore.set((tasks) => [...tasks.filter((t) => !same(t, extension, kind)), task]);
  return () => pluginTasksStore.set((tasks) => tasks.filter((t) => !same(t, extension, kind)));
}

/** Progression reçue de l'app (`ExtensionNativeProgress`, `ExtensionResourcesProgress`), de 0 à 1. */
export function setPluginTaskProgress(
  extension: string,
  value: number | null,
  kind: PluginTaskKind = "native",
): void {
  const progress = Math.min(Math.max(value ?? 0, 0), 1);
  pluginTasksStore.set((tasks) =>
    tasks.some((t) => same(t, extension, kind))
      ? tasks.map((t) => (same(t, extension, kind) ? { ...t, progress } : t))
      : tasks,
  );
}
