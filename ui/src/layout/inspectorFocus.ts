import { createStore, useStore } from "../lib/store";
import { activeChrome, isPanelOpen, layoutStore, showPanel } from "./store";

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

/**
 * Amène un réglage de la sélection à l'écran (barre d'actions, palette) : l'Inspector
 * contextuel s'il y en a un, sinon le panneau Inspector s'ouvre.
 */
export function openInspectorAt(sectionId: string): void {
  focusInspectorSection(sectionId);
  if (!activeChrome(layoutStore.get()).contextualInspector && !isPanelOpen("inspector"))
    showPanel("inspector");
}
