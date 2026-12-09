import { type CompositionRenders, events } from "../bindings";
import { createStore } from "../lib/store";

/** Rendus des compositions HyperFrames pas encore finis (0.9), pour la pastille du lecteur. */
export const compositionRendersStore = createStore<CompositionRenders>({ pending: 0, progress: 0 });

/** À appeler une fois au lancement. */
export function startCompositionRendersSync(): void {
  void events.compositionRenders.listen((e) => compositionRendersStore.set(e.payload));
}
