import { type Icon, TimelineIcon } from "../components/ui/icons";
import { defaultLayout, type LayoutNode } from "./tree";

/**
 * L'espace de travail unique (Montage). L'écran d'export était un second layout jusqu'en 0.6.0 :
 * depuis la 0.6.1, « Exporter » ouvre une colonne sur la scène (`export/exportSession.ts`) et un
 * `layouts.json` qui cite encore « export » retombe sur Montage (`parseLayoutFile`, testé).
 * Un layout n'est qu'un ARRANGEMENT de panneaux : changer de layout ne touche que l'état
 * d'affichage (testé).
 */
export type WorkspaceId = "editing";

/** Ce qui entoure l'arbre de panneaux dans un layout. */
export type WorkspaceChrome = {
  /** Bibliothèque « Ajouter » à gauche du viewer (Médias, Phrases, Texte, Transcription, Effets, Fichiers). */
  library: boolean;
  /** Inspector contextuel (~300 px) : visible seulement quand un élément est sélectionné. */
  contextualInspector: boolean;
};

export type WorkspaceDef = {
  id: WorkspaceId;
  labelKey: string;
  icon: Icon;
  /** Touche physique de `Alt+<n>`. */
  digit: number;
  chrome: WorkspaceChrome;
  make: () => LayoutNode;
};

export const WORKSPACES: WorkspaceDef[] = [
  {
    id: "editing",
    labelKey: "workspaces.editing",
    icon: TimelineIcon,
    digit: 1,
    chrome: { library: true, contextualInspector: true },
    make: defaultLayout,
  },
];

export const DEFAULT_WORKSPACE: WorkspaceId = "editing";

export function getWorkspace(id: string): WorkspaceDef | undefined {
  return WORKSPACES.find((w) => w.id === id);
}

export function isWorkspaceId(id: unknown): id is WorkspaceId {
  return typeof id === "string" && WORKSPACES.some((w) => w.id === id);
}
