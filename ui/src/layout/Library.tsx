import { AnimatePresence, m, useReducedMotion } from "motion/react";
import {
  Fragment,
  type KeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  useEffect,
  useId,
} from "react";
import { useTranslation } from "react-i18next";
import { PluginGlyph } from "../components/plugins/PluginGlyph";
import { PluginPanelView } from "../components/plugins/PluginPanelView";
import {
  CloseIcon,
  FilmIcon,
  FolderIcon,
  type Icon,
  PluginIcon,
  ShapesIcon,
  StoreIcon,
  SwatchIcon,
  TextIcon,
  TranscriptIcon,
  TransitionIcon,
} from "../components/ui/icons";
import { Tooltip } from "../components/ui/Tooltip";
import { extensionsStore } from "../extensions/extensions";
import { pluginPanels } from "../extensions/panels";
import { closeStage, openStage, type PanelKey, sameKey, stageStore } from "../extensions/stage";
import { tk } from "../i18n";
import { useStore } from "../lib/store";
import { PanelContent } from "../panels/PanelContent";
import { getPanel, panelTitle } from "../panels/registry";
import { DUR, EASE_OUT } from "../styles/motion";
import { DragLift, rememberTile } from "./DragLift";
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
  /** Panneau `stage` (0.6.5) : le bouton ouvre ou ferme la scène du plugin, pas le tiroir. */
  stage?: PanelKey;
};

/** Un onglet par panneau de `LIBRARY_PANELS`, dans le même ordre. */
const TABS: Record<string, Omit<LibraryTab, "panel">> = {
  media: { labelKey: "rail.media", icon: FilmIcon },
  text: { labelKey: "rail.text", icon: TextIcon },
  shapes: { labelKey: "rail.shapes", icon: ShapesIcon },
  transcript: { labelKey: "rail.transcript", icon: TranscriptIcon },
  transitions: { labelKey: "rail.transitions", icon: TransitionIcon },
  effects: { labelKey: "rail.effects", icon: SwatchIcon },
  // 0.3 : dossiers, clés USB, disques externes.
  files: { labelKey: "rail.files", icon: FolderIcon },
  extensions: { labelKey: "rail.extensions", icon: StoreIcon },
};

export const LIBRARY_TABS: LibraryTab[] = LIBRARY_PANELS.flatMap((panel) => {
  const tab = TABS[panel];
  return tab ? [{ panel, ...tab }] : [];
});

/**
 * Boutons d'ajout de la Scène et leur TIROIR (0.6.1, maquettes de la Scène) : une colonne de
 * boutons nommés à gauche du viewer (Médias, Texte, Transcription, Transitions, Fichiers…) ; un
 * bouton ouvre le tiroir de son panneau, pleine hauteur, contre la colonne. Le tiroir RECOUVRE
 * la scène (seul élément qui ne pousse pas) : l'image ne bouge pas. Échap, un clic hors du tiroir,
 * le même bouton ou un dépôt (`DragLift`) le referment. État d'affichage seulement
 * (`layouts.json`, fermé au lancement) ; `openPanel` et `showLibraryTab` l'ouvrent toujours (Bob,
 * palette, raccourcis, captures).
 */
export function Library() {
  const { t } = useTranslation();
  const state = useLayout();
  const { open, tab } = state.library;
  const listId = useId();
  const chrome = activeChrome(state).library;
  const def = getPanel(tab);
  const motion = useDrawerMotion();
  // Panneaux des plugins activés : des onglets de plus, après ceux de Bobine.
  const panels = pluginPanels(useStore(extensionsStore));
  const stage = useStore(stageStore);
  const plugin = panels.find((p) => p.place !== "stage" && p.tab === tab) ?? null;
  const pluginTabs: LibraryTab[] = panels.map((p) => ({
    panel: p.tab,
    labelKey: "",
    label: p.title,
    icon: PluginIcon,
    plugin: { extension: p.extension, icon: p.icon },
    ...(p.place === "stage" ? { stage: { extension: p.extension, panel: p.panel } } : {}),
  }));
  const tabs: LibraryTab[] = [...LIBRARY_TABS, ...pluginTabs];
  const title = def ? panelTitle(def) : (plugin?.title ?? "");

  const close = () => setLibraryOpen(false);

  // Échap ou un clic hors du tiroir (et hors des menus ou dialogs ouverts depuis lui) le referment.
  useEffect(() => {
    if (!open || !chrome) return;
    const onDown = (e: PointerEvent) => {
      const target = e.target instanceof Element ? e.target : null;
      if (!target) return;
      if (target.closest("[data-library], [data-library-rail], [role=menu], [role=dialog]")) return;
      setLibraryOpen(false);
    };
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      if (document.querySelector("[role=menu], [role=dialog]")) return;
      // Échap a servi à fermer le tiroir : pas aussi `edit.deselect`.
      e.preventDefault();
      const inDrawer =
        e.target instanceof Node && document.querySelector("[data-library]")?.contains(e.target);
      setLibraryOpen(false);
      // Le focus était dans le tiroir : il revient au bouton qui l'a ouvert.
      if (inDrawer) document.getElementById(`${listId}-${tab}`)?.focus({ preventScroll: true });
    };
    window.addEventListener("pointerdown", onDown, true);
    // En capture : passe avant les raccourcis globaux, qui ignorent un Échap `defaultPrevented`.
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [open, chrome, listId, tab]);

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    // Les flèches passent d’un onglet du tiroir à l’autre ; un bouton de scène se prend par Tab.
    const drawer = tabs.filter((entry) => !entry.stage);
    const index = drawer.findIndex((entry) => entry.panel === tab);
    const step = e.key === "ArrowDown" ? 1 : -1;
    const next = drawer[(index + step + drawer.length) % drawer.length];
    if (!next) return;
    showLibraryTab(next.panel);
    requestAnimationFrame(() =>
      document.getElementById(`${listId}-${next.panel}`)?.focus({ preventScroll: true }),
    );
  };

  // Recliquer l'onglet ouvert referme le tiroir ; un autre onglet l'ouvre ou le remplace.
  const choose = (panel: string) => {
    const entry = tabs.find((x) => x.panel === panel);
    if (entry?.stage) {
      if (sameKey(stage, entry.stage)) closeStage();
      else openStage(entry.stage);
      return;
    }
    if (open && panel === tab) setLibraryOpen(false);
    else showLibraryTab(panel);
  };

  if (!chrome) return null;
  return (
    <>
      {/* Au-dessus du tiroir : il glisse de dessous la colonne. */}
      <nav
        data-library-rail
        aria-label={t("rail.title")}
        className="relative z-40 flex w-library-rail shrink-0 flex-col bg-bg"
      >
        <div
          role="tablist"
          aria-orientation="vertical"
          aria-label={t("rail.title")}
          onKeyDown={onKeyDown}
          className="flex min-h-0 flex-1 flex-col items-stretch gap-1.5 overflow-x-hidden overflow-y-auto px-1.5 pt-3 [scrollbar-width:none]"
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
                selected={entry.stage ? sameKey(stage, entry.stage) : open && entry.panel === tab}
                focusable={entry.stage !== undefined || entry.panel === tab}
                listId={listId}
                onChoose={choose}
              />
            </Fragment>
          ))}
          {/* Colonne étroite : `overflow-y-auto` rendait aussi l'axe x défilant, et la barre
            verticale (souris branchée) faisait déborder les onglets en largeur, d'où une barre
            horizontale (2026-12-02). Ni l'une ni l'autre : la molette et le clavier font défiler. */}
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
            onPointerDownCapture={(e: ReactPointerEvent<HTMLElement>) => {
              focusedPanelStore.set(tab);
              rememberTile(e.target, e.clientX, e.clientY);
            }}
            className="absolute inset-y-0 left-library-rail z-30 flex w-add-drawer flex-col border-r border-border bg-surface shadow-[var(--shadow-drawer)]"
          >
            <header className="flex shrink-0 items-center gap-2 pt-4 pr-3 pb-3 pl-panel">
              <h2 className="min-w-0 flex-1 truncate text-md font-semibold text-fg">{title}</h2>
              <Tooltip label={t("window.close", { panel: title })}>
                <button
                  type="button"
                  aria-label={t("window.close", { panel: title })}
                  onClick={close}
                  className="press inline-flex size-7 shrink-0 items-center justify-center rounded-full bg-surface-raised text-fg-muted transition-colors duration-(--dur-fast) ease-(--ease-out) hover:bg-hover hover:text-fg"
                >
                  <CloseIcon size={14} aria-hidden />
                </button>
              </Tooltip>
            </header>
            {/* Zone qui défile à part : rien ne passe sous l’en-tête (titre). */}
            <div className="relative flex min-h-0 flex-1 flex-col overflow-hidden">
              {def && <PanelContent key={tab} panel={def} />}
              {plugin && <PluginPanelView key={tab} panel={plugin} />}
            </div>
          </m.aside>
        )}
      </AnimatePresence>
      <DragLift onDropped={close} />
    </>
  );
}

/**
 * Entrée du tiroir : il glisse de sous la colonne en `--dur-drawer` (260 ms, ease-out, aucun
 * ressort), sort plus vite. Mouvement réduit : un fondu, sans déplacement.
 */
function useDrawerMotion() {
  const reduced = useReducedMotion() ?? false;
  if (reduced) {
    const fade = { duration: DUR.fast, ease: EASE_OUT };
    return {
      initial: { opacity: 0 },
      animate: { opacity: 1, transition: fade },
      exit: { opacity: 0, transition: fade },
    };
  }
  return {
    initial: { x: "-100%" },
    animate: { x: 0, transition: { duration: DUR.drawer, ease: EASE_OUT } },
    exit: { x: "-100%", transition: { duration: DUR.base, ease: EASE_OUT } },
  };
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
        aria-controls={selected && !entry.stage ? `${listId}-panel` : undefined}
        tabIndex={focusable ? 0 : -1}
        onClick={() => onChoose(entry.panel)}
        className={`press flex size-11 shrink-0 items-center justify-center self-center rounded-lg transition-colors duration-(--dur-fast) ease-(--ease-out) ${
          selected ? "bg-pressed text-fg" : "text-fg-muted hover:bg-hover hover:text-fg"
        }`}
      >
        {/* Nom en infobulle seulement (hotfix 2026-11-29, demande de l'utilisateur). */}
        {entry.plugin ? (
          <PluginGlyph extension={entry.plugin.extension} icon={entry.plugin.icon} size={20} />
        ) : (
          <Glyph size={20} aria-hidden />
        )}
      </button>
    </Tooltip>
  );
}
