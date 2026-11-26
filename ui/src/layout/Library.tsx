import { AnimatePresence, m } from "motion/react";
import { type KeyboardEvent, useId } from "react";
import { useTranslation } from "react-i18next";
import { PluginPanelView } from "../components/plugins/PluginPanelView";
import {
  FilmIcon,
  FolderIcon,
  type Icon,
  PluginIcon,
  SearchIcon,
  TextIcon,
  TranscriptIcon,
  TransitionIcon,
} from "../components/ui/icons";
import { extensionsStore } from "../extensions/extensions";
import { pluginPanels } from "../extensions/panels";
import { tk } from "../i18n";
import { useStore } from "../lib/store";
import { PanelContent } from "../panels/PanelContent";
import { getPanel } from "../panels/registry";
import { useSlideMotion } from "./panelMotion";
import {
  activeChrome,
  focusedPanelStore,
  LIBRARY_PANELS,
  setLibraryOpen,
  showLibraryTab,
  useLayout,
} from "./store";

type LibraryTab = {
  panel: string;
  labelKey: string;
  /** Nom déjà dans la langue de l'interface (panneau de plugin, nommé par son manifeste). */
  label?: string;
  icon: Icon;
};

/** Un onglet par panneau de `LIBRARY_PANELS`, dans le même ordre. */
const TABS: Record<string, Omit<LibraryTab, "panel">> = {
  media: { labelKey: "rail.media", icon: FilmIcon },
  search: { labelKey: "rail.phrases", icon: SearchIcon },
  text: { labelKey: "rail.text", icon: TextIcon },
  transcript: { labelKey: "rail.transcript", icon: TranscriptIcon },
  transitions: { labelKey: "rail.transitions", icon: TransitionIcon },
  // 0.3 : dossiers, clés USB, disques externes.
  files: { labelKey: "rail.files", icon: FolderIcon },
};

export const LIBRARY_TABS: LibraryTab[] = LIBRARY_PANELS.flatMap((panel) => {
  const tab = TABS[panel];
  return tab ? [{ panel, ...tab }] : [];
});

/**
 * Bibliothèque « Ajouter » (ambiance aérée du 2026-11-24) : une colonne d'icônes NOMMÉES à
 * gauche du viewer (Médias, Texte, Transcription, Effets, Fichiers) qui ouvre le
 * panneau choisi à côté, à la demande ; recliquer l'onglet ouvert le referme et le viewer reprend
 * la place. Posée par `DockLayout` à côté du groupe `center`, comme l'Inspector contextuel : la
 * timeline garde toute la largeur dessous. État d'affichage seulement (`layouts.json`) ;
 * `openPanel` et `showLibraryTab` l'ouvrent toujours (Bob, découverte, captures).
 */
export function Library() {
  const { t } = useTranslation();
  const state = useLayout();
  const { open, tab } = state.library;
  const listId = useId();
  const chrome = activeChrome(state).library;
  const def = getPanel(tab);
  const motion = useSlideMotion({ x: -12 });
  // Panneaux des plugins activés : des onglets de plus, après ceux de Bobine.
  const panels = pluginPanels(useStore(extensionsStore));
  const plugin = panels.find((p) => p.tab === tab) ?? null;
  const tabs: LibraryTab[] = [
    ...LIBRARY_TABS,
    ...panels.map((p) => ({ panel: p.tab, labelKey: "", label: p.title, icon: PluginIcon })),
  ];

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const index = tabs.findIndex((entry) => entry.panel === tab);
    const step = e.key === "ArrowDown" ? 1 : -1;
    const next = tabs[(index + step + tabs.length) % tabs.length];
    if (!next) return;
    showLibraryTab(next.panel);
    requestAnimationFrame(() =>
      document.getElementById(`${listId}-${next.panel}`)?.focus({ preventScroll: true }),
    );
  };

  // Recliquer l'onglet ouvert referme le panneau ; un autre onglet l'ouvre ou le remplace.
  const choose = (panel: string) => {
    if (open && panel === tab) setLibraryOpen(false);
    else showLibraryTab(panel);
  };

  if (!chrome) return null;
  return (
    <>
      <nav
        data-library-rail
        aria-label={t("rail.title")}
        className="panel-card flex w-library-rail shrink-0 flex-col bg-surface"
      >
        <div
          role="tablist"
          aria-orientation="vertical"
          aria-label={t("rail.title")}
          onKeyDown={onKeyDown}
          className="flex min-h-0 flex-1 flex-col items-stretch gap-1 overflow-y-auto px-1.5 pt-3"
        >
          {tabs.map((entry) => (
            <TabButton
              key={entry.panel}
              entry={entry}
              selected={open && entry.panel === tab}
              focusable={entry.panel === tab}
              listId={listId}
              onChoose={choose}
            />
          ))}
          {/* Marge du bas DANS la zone qui défile (WebKit ignore le padding de fin d’un conteneur
            flex qui défile) : le dernier onglet n’est jamais rogné par l’angle de la carte. */}
          <span aria-hidden className="h-4 shrink-0" />
        </div>
      </nav>
      <AnimatePresence initial={false}>
        {open && (
          <m.aside
            key="library"
            data-library
            id={`${listId}-panel`}
            role="tabpanel"
            aria-labelledby={`${listId}-${tab}`}
            {...motion}
            onPointerDownCapture={() => focusedPanelStore.set(tab)}
            className="panel-card flex w-drawer shrink-0 flex-col bg-surface"
          >
            {(def || plugin) && (
              <h2 className="shrink-0 truncate px-panel pt-4 pb-1 text-md font-semibold text-fg">
                {def ? tk(def.titleKey) : plugin?.title}
              </h2>
            )}
            <div className="relative flex min-h-0 flex-1 flex-col">
              {/* Zone qui défile à part : rien ne passe sous l’en-tête (titre). */}
              <div className="relative flex min-h-0 flex-1 flex-col overflow-hidden">
                {def && <PanelContent key={tab} panel={def} />}
                {plugin && <PluginPanelView key={tab} panel={plugin} />}
              </div>
            </div>
          </m.aside>
        )}
      </AnimatePresence>
    </>
  );
}

/**
 * Onglet de la colonne : icône ET nom dessous (les débutants lisent, ils ne devinent pas une
 * icône). Pressé = panneau ouvert sur cet onglet.
 */
function TabButton({
  entry,
  selected,
  focusable,
  listId,
  onChoose,
}: {
  entry: LibraryTab;
  selected: boolean;
  focusable: boolean;
  listId: string;
  onChoose: (panel: string) => void;
}) {
  const Glyph = entry.icon;
  return (
    <button
      id={`${listId}-${entry.panel}`}
      type="button"
      role="tab"
      aria-selected={selected}
      aria-controls={selected ? `${listId}-panel` : undefined}
      tabIndex={focusable ? 0 : -1}
      onClick={() => onChoose(entry.panel)}
      className={`flex shrink-0 flex-col items-center gap-1 rounded-md px-0.5 py-2 transition-colors duration-(--dur-fast) ease-(--ease-out) ${
        selected ? "bg-pressed text-fg" : "text-fg-muted hover:bg-hover hover:text-fg"
      }`}
    >
      <Glyph size={20} aria-hidden />
      {/* Deux lignes au plus (« Transcription ») : le nom se lit toujours en entier. */}
      <span className="line-clamp-2 w-full text-center text-3xs font-medium break-words">
        {entry.label ?? tk(entry.labelKey)}
      </span>
    </button>
  );
}
