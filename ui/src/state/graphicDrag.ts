import { createStore } from "../lib/store";
import type { ShapeKind } from "../project/shapes";
import type { TitlePreset } from "../project/textAnimators";
import type { TitleTemplate } from "../project/textPresets";

/**
 * Glisser un modèle de titre du panneau Texte vers la timeline ou le viewer. Événements pointer,
 * comme les médias (`mediaDrag.ts`) : sous Windows, Tauri intercepte le drag & drop HTML5. Le
 * panneau écrit ici ; la timeline montre la cible et pose au relâchement.
 */
export type GraphicItem =
  | { type: "text"; template?: TitleTemplate; animation?: TitlePreset }
  | { type: "shape"; kind: ShapeKind };

export type GraphicDrag = {
  item: GraphicItem;
  x: number;
  y: number;
  /** `true` à la frame du relâchement. */
  dropped: boolean;
} | null;

export const graphicDragStore = createStore<GraphicDrag>(null);
