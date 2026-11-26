import type { TransitionKind } from "../bindings";
import { createStore } from "../lib/store";

/**
 * Glisser une transition du panneau Transitions vers une coupe de la timeline (V4). Fait en
 * événements pointer, comme les médias (`mediaDrag.ts`) : sous Windows, Tauri intercepte le
 * drag & drop HTML5. Le panneau écrit ici ; la timeline montre la coupe visée et pose la
 * transition au relâchement.
 */
export type TransitionDrag = {
  kind: TransitionKind;
  x: number;
  y: number;
  /** `true` à la frame du relâchement. */
  dropped: boolean;
} | null;

export const transitionDragStore = createStore<TransitionDrag>(null);
