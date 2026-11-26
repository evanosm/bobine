import type { Action } from "../../actions/registry";
import {
  AdjustIcon,
  BladeIcon,
  ChatIcon,
  CopyIcon,
  CursorIcon,
  DocumentIcon,
  DownloadIcon,
  EyeIcon,
  FilmIcon,
  FolderOpenIcon,
  HomeIcon,
  type Icon,
  ImageIcon,
  InfoIcon,
  KeyframeIcon,
  MagnetIcon,
  MicIcon,
  MoonIcon,
  PasteIcon,
  PauseIcon,
  PlayIcon,
  PlusIcon,
  RefreshIcon,
  RejectIcon,
  ResetIcon,
  RollIcon,
  SaveIcon,
  ScissorsIcon,
  SidebarIcon,
  SkipBackIcon,
  SkipForwardIcon,
  SlideIcon,
  SlipIcon,
  SparklesIcon,
  StarIcon,
  SunIcon,
  SwatchIcon,
  TextIcon,
  TrashIcon,
  UndoIcon,
  ZoomInIcon,
  ZoomOutIcon,
} from "../ui/icons";

/**
 * Catégories de la palette (refonte de la recherche) : plus fines que les groupes du registre,
 * qui servent aux menus (« Timeline » y réunissait la moitié des actions). Dans l'ordre affiché.
 */
export const CATEGORIES = [
  "project",
  "editing",
  "tools",
  "playback",
  "animation",
  "text",
  "media",
  "ai",
  "export",
  "view",
  "preferences",
] as const;
export type Category = (typeof CATEGORIES)[number];

export const CATEGORY_ICONS: Record<Category, Icon> = {
  project: FolderOpenIcon,
  editing: ScissorsIcon,
  tools: CursorIcon,
  playback: PlayIcon,
  animation: KeyframeIcon,
  text: TextIcon,
  media: FilmIcon,
  ai: SparklesIcon,
  export: DownloadIcon,
  view: EyeIcon,
  preferences: AdjustIcon,
};

/** Catégorie d'une action, d'après son id (un id inconnu tombe dans son groupe de menu). */
export function categoryOf(action: Pick<Action, "id" | "group">): Category {
  const id = action.id;
  const [prefix = "", name = ""] = id.split(".");
  if (id === "file.export" || id === "file.exportCelebration") return "export";
  if (/^file\.(theme|checkUpdates|autoUpdates|betaUpdates)/.test(id)) return "preferences";
  if (prefix === "app" || prefix === "theme") return "preferences";
  if (prefix === "file" || prefix === "composition" || prefix === "help") return "project";
  if (prefix === "edit") return "editing";
  if (prefix === "keyframes" || prefix === "motion") return "animation";
  if (prefix === "text") return "text";
  if (prefix === "media") return "media";
  if (prefix === "ai") return "ai";
  if (prefix === "playback") return "playback";
  if (prefix === "view" || prefix === "window") return "view";
  if (prefix === "timeline") {
    if (name.startsWith("tool") || name === "snapping") return "tools";
    if (name.startsWith("zoom")) return "view";
    if (/^(fadeIn|fadeOut|defaultTransition)$/.test(name)) return "animation";
    if (/^(mark|clearInOut|addMarker|previousEdit|nextEdit)/.test(name)) return "playback";
    return "editing";
  }
  return action.group === "playback" ? "playback" : action.group === "ai" ? "ai" : "view";
}

/** Icône propre aux actions les plus courantes ; sinon celle de la catégorie. */
const ACTION_ICONS: Record<string, Icon> = {
  "file.home": HomeIcon,
  "help.tour": InfoIcon,
  "help.tips": InfoIcon,
  "help.feedback": ChatIcon,
  "help.logs": DocumentIcon,
  "file.new": PlusIcon,
  "file.save": SaveIcon,
  "file.saveAs": SaveIcon,
  "file.import": ImageIcon,
  "file.importFolder": FolderOpenIcon,
  "composition.new": PlusIcon,
  "composition.duplicate": CopyIcon,
  "composition.settings": AdjustIcon,
  "media.place": FilmIcon,
  "text.importFonts": TextIcon,
  "ai.settings": AdjustIcon,
  "app.settings": AdjustIcon,
  "edit.undo": UndoIcon,
  "edit.redo": ResetIcon,
  "edit.copy": CopyIcon,
  "edit.paste": PasteIcon,
  "edit.delete": TrashIcon,
  "edit.rippleDelete": TrashIcon,
  "playback.pause": PauseIcon,
  "playback.back": SkipBackIcon,
  "playback.start": SkipBackIcon,
  "playback.end": SkipForwardIcon,
  "timeline.toolBlade": BladeIcon,
  "timeline.toolRoll": RollIcon,
  "timeline.toolSlip": SlipIcon,
  "timeline.toolSlide": SlideIcon,
  "timeline.snapping": MagnetIcon,
  "timeline.zoomIn": ZoomInIcon,
  "timeline.zoomOut": ZoomOutIcon,
  "view.viewerZoomIn": ZoomInIcon,
  "view.viewerZoomOut": ZoomOutIcon,
  "media.favorite": StarIcon,
  "media.reject": RejectIcon,
  "ai.dictate": MicIcon,
  "ai.toggleSidebar": SidebarIcon,
  "file.themeDark": MoonIcon,
  "file.themeLight": SunIcon,
  "file.checkUpdates": RefreshIcon,
  "file.autoUpdates": RefreshIcon,
};

export function iconOf(action: Pick<Action, "id" | "group">): Icon {
  if (action.id.startsWith("theme.")) return SwatchIcon;
  return ACTION_ICONS[action.id] ?? CATEGORY_ICONS[categoryOf(action)];
}

/** Minuscules et sans accents : « decoupe » trouve « Découper ». */
export function normalize(text: string): string {
  return text
    .toLowerCase()
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "");
}

/**
 * Pertinence d'un libellé pour une recherche (plus petit = mieux), `null` s'il ne correspond pas.
 * 0 : le libellé commence par la recherche ; 1 : chaque mot commence un mot du libellé ;
 * 2 : chaque mot est contenu dans le libellé ; 3 : trouvé seulement via l'id ou la catégorie.
 */
export function score(query: string, label: string, extra: string): number | null {
  const q = normalize(query).trim();
  if (!q) return 0;
  const words = q.split(/\s+/);
  const text = normalize(label);
  if (text.startsWith(q)) return 0;
  const labelWords = text.split(/[^\p{L}\p{N}]+/u);
  if (words.every((w) => labelWords.some((lw) => lw.startsWith(w)))) return 1;
  if (words.every((w) => text.includes(w))) return 2;
  const all = `${text} ${normalize(extra)}`;
  if (words.every((w) => all.includes(w))) return 3;
  return null;
}
