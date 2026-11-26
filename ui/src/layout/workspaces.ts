import { type Icon, ReelIcon, TimelineIcon } from "../components/ui/icons";
import { defaultLayout, exportLayout, type LayoutNode } from "./tree";

/**
 * L'espace de travail (Montage) et l'écran d'export, qui s'ouvre depuis le bouton « Exporter ».
 * Un layout n'est qu'un ARRANGEMENT de panneaux : le projet, la timeline, la sélection, la tête
 * de lecture et l'agent sont les mêmes partout. Changer de layout ne touche que l'état
 * d'affichage (testé). Les autres layouts livrés sont supprimés de la v1.
 */
export type WorkspaceId = "editing" | "export";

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
  {
    id: "export",
    labelKey: "workspaces.export",
    icon: ReelIcon,
    digit: 2,
    chrome: { library: false, contextualInspector: false },
    make: exportLayout,
  },
];

export const DEFAULT_WORKSPACE: WorkspaceId = "editing";

export function getWorkspace(id: string): WorkspaceDef | undefined {
  return WORKSPACES.find((w) => w.id === id);
}

export function isWorkspaceId(id: unknown): id is WorkspaceId {
  return typeof id === "string" && WORKSPACES.some((w) => w.id === id);
}
