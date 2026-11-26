import { commands } from "../bindings";
import { reportIpcError } from "../lib/ipc";
import { createStore, useStore } from "../lib/store";
import { projectStore } from "./useProject";

/**
 * Taille (pixels de séquence) des clips texte de la séquence active (V3). Un texte se
 * mesure avec ses polices : c'est Rust qui le fait (`measure_graphics`), après chaque
 * modification du projet. Sert au test de position du viewer et aux poignées.
 */
export type Size = { width: number; height: number };

export const graphicSizesStore = createStore<ReadonlyMap<string, Size>>(new Map());

let started = false;
let pending = 0;

/** Démarre le suivi (une fois, au lancement). */
export function startGraphicSizes(): void {
  if (started) return;
  started = true;
  let last: unknown = null;
  const refresh = () => {
    const project = projectStore.get().project;
    if (project === last) return;
    last = project;
    const ticket = ++pending;
    void commands
      .measureGraphics()
      .then((sizes) => {
        // Une réponse plus ancienne qu'une autre déjà demandée est ignorée.
        if (ticket !== pending) return;
        const map = new Map<string, Size>();
        for (const s of sizes) map.set(s.clip, { width: s.width ?? 0, height: s.height ?? 0 });
        graphicSizesStore.set(map);
      })
      .catch(reportIpcError);
  };
  projectStore.subscribe(refresh);
  refresh();
}

export function useGraphicSizes(): ReadonlyMap<string, Size> {
  return useStore(graphicSizesStore);
}
