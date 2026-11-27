import { AnimatePresence, m } from "motion/react";
import { InspectorPanel } from "../components/inspector/InspectorPanel";
import { tk } from "../i18n";
import { useSelection } from "../state/selection";
import { useSlideMotion } from "./panelMotion";
import { activeChrome, useLayout } from "./store";
import { panelsIn } from "./tree";

/**
 * Inspector contextuel : n'apparaît qu'avec une sélection, À CÔTÉ DU VIEWER (posé par
 * `DockLayout` dans le groupe `center`), pas en colonne pleine hauteur : la timeline garde toute
 * la largeur, comme dans Premiere ou Resolve (décision du 2026-11-19). Il glisse depuis la droite
 * avec le ressort `panel` (transform et opacité), et sort plus vite qu'il n'entre. Passer d'un
 * clip à un autre ne le rejoue pas : il reste monté tant qu'il y a une sélection.
 */
export function ContextualInspector() {
  const state = useLayout();
  const chrome = activeChrome(state);
  const selection = useSelection();
  const docked = panelsIn(state.current).includes("inspector");
  // Une transition sélectionnée (sans clip), ou les effets d'une piste (0.6-F), aussi.
  const selected =
    selection.clips.length > 0 || selection.transition != null || selection.track != null;
  const shown = chrome.contextualInspector && !docked && selected;
  const motion = useSlideMotion({ x: 24 });
  return (
    <AnimatePresence initial={false}>
      {shown && (
        <m.aside
          key="inspector"
          aria-label={tk("panels.inspector")}
          {...motion}
          className="flex w-inspector shrink-0 flex-col border-l border-border bg-surface"
        >
          <InspectorPanel />
        </m.aside>
      )}
    </AnimatePresence>
  );
}
