import { createStore, useStore } from "../lib/store";

/**
 * Demande d'amener une section de l'Inspector à l'écran (refonte UI, lot 0). La barre
 * contextuelle de la timeline appelle `focusInspectorSection("fade")` ; la `Section` qui porte
 * cet id se déplie et défile jusqu'à être visible. `nonce` change à chaque appel : redemander la
 * même section la ramène encore.
 */
export type InspectorFocusRequest = { sectionId: string; nonce: number };

const store = createStore<InspectorFocusRequest | null>(null);

export function focusInspectorSection(sectionId: string): void {
  store.set((current) => ({ sectionId, nonce: (current?.nonce ?? 0) + 1 }));
}

/** Dernière demande (ou `null`) ; à suivre dans un effet qui dépend de `nonce`. */
export function useInspectorFocus(): InspectorFocusRequest | null {
  return useStore(store);
}

/** Lecture hors React (tests, gestionnaires d'événements). */
export function inspectorFocusRequest(): InspectorFocusRequest | null {
  return store.get();
}
