import type { PastedClip_Deserialize as PastedClip, TrackKind } from "../bindings";
import { createStore, useStore } from "../lib/store";

/**
 * Sélection courante : de l'état d'AFFICHAGE, partagé par la Timeline, l'Inspector et le
 * panneau Médias. Rien de tout ça n'entre dans le projet ni dans l'historique.
 */
export type Selection = {
  /** Clips sélectionnés (les clips liés y sont, sauf sélection Alt-clic). */
  clips: string[];
  marker: string | null;
  /** Médias sélectionnés dans le panneau Médias. */
  media: string[];
  /** Transition sélectionnée sur une coupe (V4) : l'Inspector montre ses réglages. */
  transition?: string | null;
  /** Espace vide d'une piste (flicks), avant un clip : Suppr le referme. */
  gap?: Gap | null;
};

export type Gap = { track: string; start: number; end: number };

export const selectionStore = createStore<Selection>({
  clips: [],
  marker: null,
  media: [],
  transition: null,
  gap: null,
});

/** Sélectionne un espace vide : le reste de la sélection de la timeline est vidé. */
export function selectGap(gap: Gap | null): void {
  selectionStore.set((s) => ({
    ...s,
    gap,
    clips: gap ? [] : s.clips,
    marker: gap ? null : s.marker,
    transition: gap ? null : (s.transition ?? null),
  }));
}

export function useSelection(): Selection {
  return useStore(selectionStore);
}

export function selectClips(clips: string[]): void {
  selectionStore.set((s) => ({
    ...s,
    clips,
    marker: null,
    transition: null,
    gap: null,
  }));
}

export function selectMarker(marker: string | null): void {
  selectionStore.set((s) => ({
    ...s,
    marker,
    clips: marker ? [] : s.clips,
    transition: marker ? null : (s.transition ?? null),
    gap: marker ? null : (s.gap ?? null),
  }));
}

/** Sélectionne une transition (V4) : les clips et le marqueur sont désélectionnés. */
export function selectTransition(transition: string | null): void {
  selectionStore.set((s) => ({
    ...s,
    transition,
    clips: transition ? [] : s.clips,
    marker: transition ? null : s.marker,
    gap: transition ? null : (s.gap ?? null),
  }));
}

export function selectMedia(media: string[]): void {
  selectionStore.set((s) => ({ ...s, media }));
}

/**
 * Presse-papiers de clips (copier, couper, coller), interne à l'app : un INSTANTANÉ de chaque
 * groupe de clips liés (clip et piste, le clip copié d'abord), pas des ids. Coller marche donc
 * après un « couper » ou dans une autre composition (audit timeline-5).
 */
export type ClipboardGroup = (PastedClip & { kind: TrackKind })[];
export const clipboardStore = createStore<ClipboardGroup[]>([]);
