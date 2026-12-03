import type { ComponentType } from "react";
import { browserStore } from "../browser/store";
import { FilesPanel } from "../components/browser/FilesPanel";
import { quickAccessPanel } from "../components/browser/QuickAccessPanel";
import { DerushPanel } from "../components/derush/DerushPanel";
import { EffectsPanel } from "../components/effects/EffectsPanel";
import { HistoryPanel } from "../components/history/HistoryPanel";
import { InspectorPanel } from "../components/inspector/InspectorPanel";
import { CurvePanel } from "../components/keyframes/CurvePanel";
import { MediaPanel } from "../components/media/MediaPanel";
import { ExtensionsPanel } from "../components/plugins/ExtensionsPanel";
import { SearchPanel } from "../components/search/SearchPanel";
import { StatsPanel } from "../components/stats/StatsPanel";
import { ShapesPanel, TextPanel } from "../components/text/TextPanel";
import { TimelinePanel } from "../components/timeline/TimelinePanel";
import { TranscriptPanel } from "../components/transcript/TranscriptPanel";
import { TransitionsPanel } from "../components/transitions/TransitionsPanel";
import {
  AdjustIcon,
  FilmIcon,
  FolderIcon,
  HistoryIcon,
  type Icon,
  KeyframeIcon,
  ReelIcon,
  SearchIcon,
  ShapesIcon,
  StatsIcon,
  StoreIcon,
  SwatchIcon,
  TextIcon,
  TimelineIcon,
  TranscriptIcon,
  TransitionIcon,
  ViewerIcon,
} from "../components/ui/icons";
import { ViewerPanel } from "../components/viewer/ViewerPanel";
import { tk } from "../i18n";
import { useStore } from "../lib/store";

/**
 * Registre des panneaux (knowledge/04). Ajouter un panneau = ajouter une entrée ici, rien
 * d'autre : il apparaît dans le menu Fenêtre et la palette, et peut être placé dans le layout.
 *
 * Contrat de panneau : un panneau lit le projet par les requêtes
 * publiques (`useProject`, `commands.get…`) et n'agit que via `dispatch`. Pas d'accès direct
 * au store d'un autre panneau.
 */
export type PanelDef = {
  /** Id stable : il est enregistré dans les layouts des utilisateurs. */
  id: string;
  titleKey: string;
  icon: Icon;
  component: ComponentType;
  /** Absent du menu Fenêtre : le panneau appartient à un layout (Export). */
  hidden?: boolean;
  /** Fond transparent (le Viewer : l'image est dessinée par wgpu sous la webview). */
  transparent?: boolean;
  /** Titre donné par l'utilisateur (panneau d'instance), affiché à la place de `titleKey`. */
  label?: string;
  /** Couleur de l'icône d'onglet (panneau d'instance : couleur de l'accès rapide). */
  tint?: string;
};

export const PANELS: PanelDef[] = [
  { id: "media", titleKey: "panels.media", icon: FilmIcon, component: MediaPanel },
  {
    id: "viewer",
    titleKey: "panels.viewer",
    icon: ViewerIcon,
    component: ViewerPanel,
    transparent: true,
  },
  {
    id: "inspector",
    titleKey: "panels.inspector",
    icon: AdjustIcon,
    component: InspectorPanel,
  },
  { id: "timeline", titleKey: "panels.timeline", icon: TimelineIcon, component: TimelinePanel },
  { id: "history", titleKey: "panels.history", icon: HistoryIcon, component: HistoryPanel },
  { id: "stats", titleKey: "panels.stats", icon: StatsIcon, component: StatsPanel },
  // Transcription : l'id `transcript` est celui des layouts déjà enregistrés par les utilisateurs.
  {
    id: "transcript",
    titleKey: "panels.transcript",
    icon: TranscriptIcon,
    component: TranscriptPanel,
  },
  { id: "search", titleKey: "panels.search", icon: SearchIcon, component: SearchPanel },
  { id: "text", titleKey: "panels.text", icon: TextIcon, component: TextPanel },
  { id: "shapes", titleKey: "panels.shapes", icon: ShapesIcon, component: ShapesPanel },
  {
    id: "transitions",
    titleKey: "panels.transitions",
    icon: TransitionIcon,
    component: TransitionsPanel,
  },
  // 0.5 (lot E2) : effets d'image, posés d'un geste, dans la bibliothèque à côté de Transitions.
  { id: "effects", titleKey: "panels.effects", icon: SwatchIcon, component: EffectsPanel },
  // V5 : éditeur d'easing en grand (layout Keyframes).
  { id: "curve", titleKey: "panels.curve", icon: KeyframeIcon, component: CurvePanel },
  // 0.3 : dossiers, clés USB et disques externes (bibliothèque, ou ancré dans le layout).
  { id: "files", titleKey: "panels.files", icon: FolderIcon, component: FilesPanel },
  // Dérush (lot D3, 2026-12-03) : moments des rushes, ancré dans la colonne latérale (l'image reste visible).
  { id: "derush", titleKey: "panels.derush", icon: ReelIcon, component: DerushPanel },
  // Marketplace et extensions installées, dans la bibliothèque (2026-11-26).
  { id: "extensions", titleKey: "panels.extensions", icon: StoreIcon, component: ExtensionsPanel },
];

/**
 * Panneau du registre, ou panneau d'instance (`browser:<id>`, un accès rapide ouvert « dans un
 * panneau »). Un accès rapide supprimé donne un panneau qui le dit et propose de se fermer.
 */
export function getPanel(id: string): PanelDef | undefined {
  return PANELS.find((p) => p.id === id) ?? quickAccessPanel(id);
}

/** Titre affiché d'un panneau (nom donné par l'utilisateur ou clé traduite). */
export function panelTitle(def: PanelDef): string {
  return def.label ?? tk(def.titleKey);
}

/** Re-rend un composant quand le titre ou la couleur d'un panneau d'instance change. */
export function usePanelTitles(): void {
  useStore(browserStore);
}

export const PANEL_IDS = PANELS.map((p) => p.id);
