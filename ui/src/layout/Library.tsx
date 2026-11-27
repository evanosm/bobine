import { AnimatePresence, m } from "motion/react";
import { Fragment, type KeyboardEvent, useId } from "react";
import { useTranslation } from "react-i18next";
import { PluginGlyph } from "../components/plugins/PluginGlyph";
import { PluginPanelView } from "../components/plugins/PluginPanelView";
import {
  FilmIcon,
  FolderIcon,
  type Icon,
  PluginIcon,
  SearchIcon,
  StoreIcon,
  TextIcon,
  TranscriptIcon,
  TransitionIcon,
} from "../components/ui/icons";
import { Tooltip } from "../components/ui/Tooltip";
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
  /** Panneau de plugin : son icône de manifeste remplace `icon`. */
  plugin?: { extension: string; icon: string | null };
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
  extensions: { labelKey: "rail.extensions", icon: StoreIcon },
};

export const LIBRARY_TABS: LibraryTab[] = LIBRARY_PANELS.flatMap((panel) => {
  const tab = TABS[panel];
  return tab ? [{ panel, ...tab }] : [];
});

/**
 * Bibliothèque « Ajouter » (ambiance aérée du 2026-11-24) : une colonne d'icônes (noms en infobulle) à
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
  const pluginTabs: LibraryTab[] = panels.map((p) => ({
    panel: p.tab,
    labelKey: "",
    label: p.title,
    icon: PluginIcon,
    plugin: { extension: p.extension, icon: p.icon },
  }));
  const tabs: LibraryTab[] = [...LIBRARY_TABS, ...pluginTabs];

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
        className="flex w-library-rail shrink-0 flex-col bg-bg"
      >
        <div
          role="tablist"
          aria-orientation="vertical"
          aria-label={t("rail.title")}
          onKeyDown={onKeyDown}
          className="flex min-h-0 flex-1 flex-col items-stretch gap-1.5 overflow-y-auto px-1.5 pt-3"
        >
          {tabs.map((entry, index) => (
            <Fragment key={entry.panel}>
              {/* Les plugins après un trait : on voit ce qui est Bobine et ce qui est ajouté. */}
              {index === LIBRARY_TABS.length && (
                <span
                  aria-hidden
                  data-plugin-divider
                  className="mx-2 my-1.5 h-px shrink-0 bg-border"
                />
              )}
              <TabButton
                entry={entry}
                selected={open && entry.panel === tab}
                focusable={entry.panel === tab}
                listId={listId}
                onChoose={choose}
              />
            </Fragment>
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
            className="flex w-drawer shrink-0 flex-col border-x border-border bg-surface"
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
 * Bouton d'ajout de la Scène (2026-11-27) : icône et nom dessous, posé sur le fond de la fenêtre,
 * sans carte autour (l'audit relevait un rail d'icônes muettes). Le nom complet reste en infobulle
 * quand il est coupé. Pressé = panneau ouvert sur cet onglet.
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
  const label = entry.label ?? tk(entry.labelKey);
  return (
    <Tooltip label={label} side="right">
      <button
        id={`${listId}-${entry.panel}`}
        type="button"
        role="tab"
        aria-label={label}
        aria-selected={selected}
        aria-controls={selected ? `${listId}-panel` : undefined}
        tabIndex={focusable ? 0 : -1}
        onClick={() => onChoose(entry.panel)}
        className={`press flex h-15 shrink-0 flex-col items-center justify-center gap-1 rounded-lg px-1 transition-colors duration-(--dur-fast) ease-(--ease-out) ${
          selected ? "bg-pressed text-fg" : "text-fg-muted hover:bg-hover hover:text-fg"
        }`}
      >
        <span className="flex text-fg">
          {entry.plugin ? (
            <PluginGlyph extension={entry.plugin.extension} icon={entry.plugin.icon} size={20} />
          ) : (
            <Glyph size={20} aria-hidden />
          )}
        </span>
        <span aria-hidden className="max-w-full truncate text-3xs font-medium">
          {label}
        </span>
      </button>
    </Tooltip>
  );
}
