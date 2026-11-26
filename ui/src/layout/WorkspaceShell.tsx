import { AnimatePresence, m } from "motion/react";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { AgentDock } from "../components/ai/AgentSidebar";
import { IconButton } from "../components/ui/Button";
import { CloseIcon } from "../components/ui/icons";
import { useStore } from "../lib/store";
import { PanelContent } from "../panels/PanelContent";
import { getPanel, panelTitle, usePanelTitles } from "../panels/registry";
import { homeStore } from "../state/home";
import { mediaDragStore } from "../state/mediaDrag";
import { transitionDragStore } from "../state/transitionDrag";
import { DockLayout } from "./DockLayout";
import { useSlideMotion } from "./panelMotion";
import { activeChrome, drawerStore, pinPanel, useLayout } from "./store";

/**
 * Habillage d'un layout de travail autour de l'arbre de panneaux (refonte du 2026-11-19) :
 *
 *   [bibliothèque « Ajouter »] [viewer] [Inspector si sélection]
 *   [timeline pleine largeur ....................................]   ◉ Bobine
 *
 * Bibliothèque et Inspector sont posés par `DockLayout` à côté du viewer (groupe `center`) ;
 * ici, le tiroir flottant des panneaux d'appoint (Historique, Recherche…) et l'agent (pastille,
 * conversation flottante). Rien ici ne touche au projet : c'est de l'état d'affichage.
 */
export function WorkspaceShell() {
  const state = useLayout();
  const chrome = activeChrome(state);
  // Accueil par-dessus : le projet caché ne prend ni le focus ni les clics (Tab, lecteurs d'écran).
  const home = useStore(homeStore);

  return (
    <div className="relative flex min-h-0 flex-1" inert={home}>
      <div className="relative flex min-w-0 flex-1 flex-col">
        <DockLayout />
        {chrome.library && <Drawer />}
      </div>
      <AgentDock />
    </div>
  );
}

/**
 * Tiroir des panneaux d'appoint (Historique, Recherche, Statistiques) : il s'ouvre depuis le
 * menu « … » ou la palette et se replie seul (clic ailleurs, Échap, ou dépôt d'un média sur la
 * timeline). « Épingler » l'ancre dans le layout.
 */
function Drawer() {
  const { t } = useTranslation();
  const panel = useStore(drawerStore);
  usePanelTitles();
  const ref = useRef<HTMLDivElement>(null);
  const def = panel ? getPanel(panel) : undefined;
  const motion = useSlideMotion({ x: -16 });

  useEffect(() => {
    if (!panel) return;
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const onDown = (e: PointerEvent) => {
      const target = e.target instanceof Element ? e.target : null;
      // Clic dans le tiroir ou dans un menu ouvert depuis le tiroir.
      if (!target || ref.current?.contains(target)) return;
      if (target.closest("[role=menu], [role=dialog]")) return;
      drawerStore.set(null);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !document.querySelector("[role=menu], [role=dialog]")) {
        // Échap a servi à fermer le tiroir : pas aussi `edit.deselect` (audit shell-5).
        e.preventDefault();
        const inDrawer = e.target instanceof Node && ref.current?.contains(e.target);
        drawerStore.set(null);
        // Le focus était dans le tiroir : il revient à ce qui l'avait avant l'ouverture.
        if (inDrawer && opener?.isConnected) opener.focus();
      }
    };
    // Un média ou une transition (V4) déposés sur la timeline : le tiroir a servi, il se replie.
    let dragging = false;
    const onDrag = (drag: unknown) => {
      if (drag) dragging = true;
      else if (dragging) drawerStore.set(null);
    };
    const stopMedia = mediaDragStore.subscribe(() => onDrag(mediaDragStore.get()));
    const stopTransition = transitionDragStore.subscribe(() => onDrag(transitionDragStore.get()));
    window.addEventListener("pointerdown", onDown, true);
    // En capture : passe avant les raccourcis globaux (`startShortcuts`), qui ignorent alors
    // un Échap déjà `defaultPrevented`.
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("keydown", onKey, true);
      stopMedia();
      stopTransition();
    };
  }, [panel]);

  return (
    <AnimatePresence>
      {panel && def && (
        <m.div
          key={panel}
          ref={ref}
          role="complementary"
          aria-label={panelTitle(def)}
          {...motion}
          className="absolute inset-y-[calc(var(--spacing-gutter)/2)] left-[calc(var(--spacing-gutter)/2)] z-30 flex w-drawer flex-col overflow-hidden rounded-(--radius-panel) bg-surface shadow-[var(--shadow-float)]"
        >
          <header className="flex h-14 shrink-0 items-center gap-1 pr-2 pl-panel">
            <h2 className="flex-1 truncate text-md font-semibold">{panelTitle(def)}</h2>
            <button
              type="button"
              onClick={() => pinPanel(panel)}
              className="h-field rounded-md px-2.5 text-2xs font-medium text-fg-muted hover:bg-hover hover:text-fg"
            >
              {t("rail.pin")}
            </button>
            <IconButton
              icon={CloseIcon}
              label={t("window.close", { panel: panelTitle(def) })}
              onClick={() => drawerStore.set(null)}
            />
          </header>
          <div className="relative flex min-h-0 flex-1 flex-col">
            <PanelContent panel={def} />
          </div>
        </m.div>
      )}
    </AnimatePresence>
  );
}
