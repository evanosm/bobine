import { type ClipCache, events } from "../bindings";
import { createStore } from "../lib/store";

/**
 * Images prêtes des compositions HyperFrames (0.9), par clip : aperçu en direct (plages en secondes
 * de la composition) ou rendu en cache. Dessinées en trait sous le clip de la timeline.
 */
export const compositionCacheStore = createStore<ReadonlyMap<string, ClipCache>>(new Map());

/** À appeler une fois au lancement. */
export function startCompositionCacheSync(): void {
  void events.compositionCache.listen((e) => {
    compositionCacheStore.set(new Map(e.payload.clips.map((c) => [c.clip, c])));
  });
}
