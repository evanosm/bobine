import {
  Fragment,
  type KeyboardEvent,
  memo,
  type PointerEvent,
  useEffect,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { PluginStage } from "../components/plugins/PluginStage";
import { BAND_HEIGHT, liveHeightStore, useTimelineMode } from "../components/timeline/timelineMode";
import { AttachIcon, CloseIcon } from "../components/ui/icons";
import { createStore, useStore } from "../lib/store";
import { PanelContent } from "../panels/PanelContent";
import { getPanel, panelTitle, usePanelTitles } from "../panels/registry";
import { keyframeSelectionStore } from "../project/keyframes";
import { ContextualInspector } from "./ContextualInspector";
import { Library } from "./Library";
import {
  closePanel,
  customizeStore,
  dropPanel,
  exitMaximized,
  focusedPanelStore,
  maximizedStore,
  selectTab,
  setSplitSizes,
  toggleMaximized,
  useLayout,
} from "./store";
import {
  type DropZone,
  type LayoutNode,
  panelsIn,
  type SplitNode,
  showsTabBar,
  type TabsNode,
} from "./tree";

/**
 * Affichage de l'arbre de layout (knowledge/04). Les séparateurs se glissent à la souris et
 * se règlent au clavier (flèches) ; un onglet se dépose au centre d'un groupe (nouvel onglet)
 * ou sur un de ses bords (nouveau groupe).
 *
 * Le glisser-déposer est fait à la main (événements pointer), pas en HTML5 : sous Windows,
 * Tauri intercepte le drag & drop natif de la webview pour les fichiers.
 */
export function DockLayout() {
  const { current } = useLayout();
  const maximizedPanel = useStore(maximizedStore);
  // Un panneau fermé entre-temps ne reste pas agrandi.
  const maximized =
    maximizedPanel && panelsIn(current).includes(maximizedPanel) ? maximizedPanel : null;
  return (
    <div className="relative min-h-0 flex-1">
      <div className="absolute inset-0 flex border-[calc(var(--spacing-gutter)/2)] border-bg">
        {maximized ? (
          <TabGroup
            node={{ type: "tabs", id: "maximized", panels: [maximized], active: maximized }}
            maximized
          />
        ) : (
          <Node node={current} />
        )}
      </div>
      {maximized && <ExitMaximized />}
      <DropOverlay />
    </div>
  );
}

/**
 * Bouton de sortie du plein écran, comme un lecteur vidéo : il apparaît au mouvement de la souris
 * (ou au focus clavier) et se retire après 2,5 s d'immobilité. Échap sort aussi (`window.exitMaximized`).
 */
function ExitMaximized() {
  const { t } = useTranslation();
  const [awake, setAwake] = useState(true);
  useEffect(() => {
    let timer = window.setTimeout(() => setAwake(false), 2500);
    const wake = () => {
      setAwake(true);
      window.clearTimeout(timer);
      timer = window.setTimeout(() => setAwake(false), 2500);
    };
    window.addEventListener("pointermove", wake);
    return () => {
      window.removeEventListener("pointermove", wake);
      window.clearTimeout(timer);
    };
  }, []);
  return (
    <button
      type="button"
      aria-label={t("window.exitMaximized")}
      title={`${t("window.exitMaximized")} (${t("window.exitMaximizedHint")})`}
      className={`absolute top-4 right-4 z-10 flex h-11 items-center gap-2 rounded-full bg-overlay px-4 text-sm text-fg shadow-[var(--shadow-float)] transition-opacity duration-(--dur-base) ease-(--ease-out) hover:bg-hover focus-visible:opacity-100 ${
        awake ? "opacity-100" : "pointer-events-none opacity-0"
      }`}
      onClick={exitMaximized}
    >
      <AttachIcon size={16} aria-hidden />
      <span>{t("window.exitMaximized")}</span>
    </button>
  );
}

// `memo` : pendant le glisser d'un séparateur, seul le Split concerné se re-rend, pas tout le
// sous-arbre (viewer, timeline, Inspector) dont les nœuds n'ont pas changé.
const Node = memo(function Node({ node }: { node: LayoutNode }) {
  if (node.type === "split") return <Split node={node} />;
  // Le viewer reçoit la bibliothèque « Ajouter » à sa gauche et l'Inspector contextuel à sa
  // droite (selon l'habillage du layout) : la timeline, dessous, garde toute la largeur.
  if (node.id === "center")
    return (
      // `relative` : le tiroir d'ajout se pose au-dessus de la scène, contre les boutons d'ajout.
      <div className="relative flex min-h-0 min-w-0 flex-1">
        <Library />
        {/* Un panneau de plugin `stage` (0.6.5) se pose sur la zone de l'image, viewer monté dessous. */}
        <div className="relative flex min-h-0 min-w-0 flex-1">
          <TabGroup node={node} />
          <PluginStage />
        </div>
        <ContextualInspector />
      </div>
    );
  return <TabGroup node={node} />;
});

/** Épaisseur d'un séparateur, en pixels CSS (`w-px` / `h-px`). Il est opaque (couleur `bg`). */
const GUTTER = 1;

/** Nom du premier panneau d'un nœud (libellé accessible d'un séparateur). */
function firstPanelTitle(node: LayoutNode | undefined): string {
  const def = node ? getPanel(panelsIn(node)[0] ?? "") : undefined;
  return def ? panelTitle(def) : "";
}

function Split({ node }: { node: SplitNode }) {
  const { t } = useTranslation();
  // Panneau Courbe sans keyframe choisi : une bande avec la consigne, la timeline prend la place
  // (audit visuel du 2026-11-19).
  const keyframesChosen = useStore(keyframeSelectionStore).length > 0;
  const collapsed = (child: LayoutNode) =>
    child.type === "tabs" && child.active === "curve" && !keyframesChosen;
  const ref = useRef<HTMLDivElement>(null);
  const horizontal = node.direction === "row";
  const [live, setLive] = useState<number[] | null>(null);
  const sizes = live ?? node.sizes;
  // Parts rapportées aux enfants dépliés : une somme de `flex-grow` sous 1 ne distribue qu'une
  // fraction de la place (bande vide sous la timeline du layout Keyframes, audit du 2026-11-24).
  // Timeline sous la scène (0.6.1) : en Bande, hauteur fixe ; pendant le geste de sa poignée,
  // la hauteur suivie ; en Pistes, la part du séparateur. La scène, au-dessus, prend le reste.
  const mode = useTimelineMode();
  const liveHeight = useStore(liveHeightStore);
  const docked = (child: LayoutNode) =>
    !horizontal && child.type === "tabs" && child.active === "timeline";
  const fixedHeight = liveHeight ?? (mode === "band" ? BAND_HEIGHT : null);
  const fixed = (child: LayoutNode) => docked(child) && fixedHeight != null;
  const share = (exclude: (child: LayoutNode) => boolean) =>
    node.children.reduce((sum, child, i) => sum + (exclude(child) ? 0 : (sizes[i] ?? 0)), 0);
  const open = share(collapsed);
  // Une timeline de hauteur fixe ne compte pas : les autres se partagent toute la place restante.
  const flowing = share((child) => collapsed(child) || fixed(child));
  const grow = (i: number) => (sizes[i] ?? 0) / (open || 1);
  const flowGrow = (i: number) => (sizes[i] ?? 0) / (flowing || 1);

  const startDrag = (index: number, e: PointerEvent<HTMLDivElement>) => {
    const container = ref.current;
    if (!container) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const rect = container.getBoundingClientRect();
    const total = (horizontal ? rect.width : rect.height) - GUTTER * (node.children.length - 1);
    const start = horizontal ? e.clientX : e.clientY;
    const initial = [...node.sizes];
    const target = e.currentTarget;
    let latest = initial;
    // Un rendu par image au plus, quelle que soit la cadence du pointeur.
    let frame = 0;
    const move = (ev: globalThis.PointerEvent) => {
      const delta = ((horizontal ? ev.clientX : ev.clientY) - start) / Math.max(total, 1);
      latest = resizePair(initial, index, delta);
      if (!frame)
        frame = requestAnimationFrame(() => {
          frame = 0;
          setLive(latest);
        });
    };
    const up = () => {
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", up);
      target.removeEventListener("pointercancel", up);
      target.removeEventListener("lostpointercapture", up);
      cancelAnimationFrame(frame);
      frame = 0;
      setLive(null);
      setSplitSizes(node.id, latest);
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", up);
    // Pointeur perdu (fenêtre quittée, geste système) : on garde la taille atteinte.
    target.addEventListener("pointercancel", up);
    target.addEventListener("lostpointercapture", up);
  };

  const onKey = (index: number, e: KeyboardEvent<HTMLDivElement>) => {
    const back = horizontal ? "ArrowLeft" : "ArrowUp";
    const forward = horizontal ? "ArrowRight" : "ArrowDown";
    if (e.key !== back && e.key !== forward) return;
    e.preventDefault();
    e.stopPropagation();
    const step = (e.shiftKey ? 0.1 : 0.02) * (e.key === back ? -1 : 1);
    setSplitSizes(node.id, resizePair(node.sizes, index, step));
  };

  return (
    <div
      ref={ref}
      className={`flex min-h-0 min-w-0 flex-1 ${horizontal ? "flex-row" : "flex-col"}`}
    >
      {node.children.map((child, i) => (
        <Fragment key={child.id}>
          {i > 0 && fixed(child) && (
            // En Bande, la hauteur se change par la poignée de la timeline, pas par le séparateur.
            <div aria-hidden className="h-px shrink-0 bg-bg" />
          )}
          {i > 0 && !fixed(child) && (
            // biome-ignore lint/a11y/useSemanticElements: un séparateur redimensionnable n'a pas d'élément HTML natif
            <div
              role="separator"
              tabIndex={0}
              aria-label={t("window.resize", {
                before: firstPanelTitle(node.children[i - 1]),
                after: firstPanelTitle(child),
              })}
              aria-orientation={horizontal ? "vertical" : "horizontal"}
              aria-valuenow={Math.round((sizes[i - 1] ?? 0) * 100)}
              aria-valuemin={0}
              aria-valuemax={100}
              className={`relative z-30 shrink-0 bg-bg transition-colors duration-(--dur-fast) ease-(--ease-out) before:absolute hover:bg-border-strong focus-visible:bg-accent focus-visible:outline-none ${
                horizontal
                  ? "w-px cursor-col-resize before:inset-y-0 before:-inset-x-1"
                  : "h-px cursor-row-resize before:inset-x-0 before:-inset-y-1"
              }`}
              onPointerDown={(e) => startDrag(i - 1, e)}
              onKeyDown={(e) => onKey(i - 1, e)}
            />
          )}
          <div
            className="flex min-h-0 min-w-0"
            data-timeline-dock={docked(child) ? "" : undefined}
            data-tracks-share={docked(child) ? grow(i) : undefined}
            style={{
              flex: collapsed(child)
                ? "0 0 auto"
                : fixed(child)
                  ? `0 0 ${fixedHeight}px`
                  : `${flowGrow(i)} 1 0px`,
            }}
          >
            <Node node={child} />
          </div>
        </Fragment>
      ))}
    </div>
  );
}

/** Déplace la frontière entre les enfants `index` et `index + 1` de `delta` (en part). */
function resizePair(sizes: number[], index: number, delta: number): number[] {
  const next = [...sizes];
  const a = next[index] ?? 0;
  const b = next[index + 1] ?? 0;
  const min = 0.06;
  const clamped = Math.max(min - a, Math.min(b - min, delta));
  next[index] = a + clamped;
  next[index + 1] = b - clamped;
  return next;
}

// --- Onglets et glisser-déposer ---------------------------------------------------------

type DragState = {
  panel: string;
  x: number;
  y: number;
  target: { tabsId: string; zone: DropZone; rect: DOMRect } | null;
} | null;

const dragStore = createStore<DragState>(null);

function zoneAt(rect: DOMRect, x: number, y: number, overHeader: boolean): DropZone {
  if (overHeader) return "center";
  const rx = (x - rect.left) / rect.width;
  const ry = (y - rect.top) / rect.height;
  const edge = 0.25;
  const distances: [DropZone, number][] = [
    ["left", rx],
    ["right", 1 - rx],
    ["top", ry],
    ["bottom", 1 - ry],
  ];
  const [zone, distance] = distances.reduce((best, d) => (d[1] < best[1] ? d : best));
  return distance < edge ? zone : "center";
}

function updateDrag(panel: string, x: number, y: number) {
  const element = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-tabs-id]");
  if (!element?.dataset.tabsId) {
    dragStore.set({ panel, x, y, target: null });
    return;
  }
  const rect = element.getBoundingClientRect();
  const header = element.querySelector("[data-tabs-header]")?.getBoundingClientRect();
  const overHeader = header ? y <= header.bottom : false;
  dragStore.set({
    panel,
    x,
    y,
    target: { tabsId: element.dataset.tabsId, zone: zoneAt(rect, x, y, overHeader), rect },
  });
}

const TabGroup = memo(function TabGroup({
  node,
  maximized = false,
}: {
  node: TabsNode;
  maximized?: boolean;
}) {
  const { t } = useTranslation();
  const customizing = useStore(customizeStore);
  usePanelTitles();
  const active = getPanel(node.active);

  const onTabDown = (panel: string, e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || maximized) return;
    const start = { x: e.clientX, y: e.clientY };
    let dragging = false;
    const move = (ev: globalThis.PointerEvent) => {
      if (!dragging && Math.hypot(ev.clientX - start.x, ev.clientY - start.y) < 6) return;
      dragging = true;
      updateDrag(panel, ev.clientX, ev.clientY);
    };
    const stop = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("keydown", onKey, true);
      dragStore.set(null);
    };
    const up = () => {
      const state = dragStore.get();
      stop();
      if (dragging && state?.target) dropPanel(panel, state.target.tabsId, state.target.zone);
      else if (!dragging) selectTab(panel);
    };
    // Glisser commencé par erreur : Échap (ou un pointeur perdu) l'annule sans rien déposer.
    const cancel = () => stop();
    const onKey = (ev: globalThis.KeyboardEvent) => {
      if (ev.key !== "Escape" || !dragging) return;
      ev.preventDefault();
      ev.stopPropagation();
      stop();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("keydown", onKey, true);
  };

  // Onglets au clavier (tablist ARIA) : ←/→ passent d'un onglet à l'autre, Suppr ferme.
  const onTabKey = (id: string, e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      selectTab(id);
      return;
    }
    if (e.key === "Delete") {
      e.preventDefault();
      closePanel(id);
      return;
    }
    const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const tabs = Array.from(
      e.currentTarget.closest("[role=tablist]")?.querySelectorAll<HTMLElement>("[role=tab]") ?? [],
    );
    const index = tabs.indexOf(e.currentTarget);
    const next = tabs[(index + step + tabs.length) % tabs.length];
    const nextId = next?.dataset.panel;
    if (!next || !nextId) return;
    selectTab(nextId);
    next.focus();
  };

  return (
    <section
      data-tabs-id={node.id}
      className="panel-card flex min-h-0 min-w-0 flex-1 flex-col"
      onPointerDownCapture={() => focusedPanelStore.set(node.active)}
    >
      <div
        data-tabs-header
        role="tablist"
        hidden={!showsTabBar(node.panels, customizing) && !maximized}
        className="flex h-12 shrink-0 items-center gap-1 overflow-x-auto [scrollbar-width:none] bg-surface px-2.5"
      >
        {node.panels.map((id) => {
          const def = getPanel(id);
          if (!def) return null;
          const selected = id === node.active;
          const Icon = def.icon;
          return (
            // Le bouton de fermeture est à côté de l'onglet, pas dedans (pas d'élément
            // interactif dans un autre) : au clavier, l'onglet se ferme avec Suppr.
            <div
              key={id}
              className={`group relative flex h-8 shrink-0 items-center rounded-md pr-1 text-sm transition-colors duration-(--dur-fast) ease-(--ease-out) ${
                selected
                  ? "bg-pressed text-fg shadow-[var(--shadow-control)]"
                  : "text-fg-muted hover:bg-hover hover:text-fg"
              }`}
            >
              <div
                role="tab"
                data-panel={id}
                // Un seul onglet dans l'ordre de tabulation : les flèches mènent aux autres.
                tabIndex={selected ? 0 : -1}
                aria-selected={selected}
                className="flex h-full cursor-default items-center gap-1.5 rounded-md pr-1.5 pl-2"
                onPointerDown={(e) => onTabDown(id, e)}
                onDoubleClick={() => toggleMaximized(id)}
                onKeyDown={(e) => onTabKey(id, e)}
              >
                <span className="flex" style={def.tint ? { color: def.tint } : undefined}>
                  <Icon size={14} aria-hidden />
                </span>
                <span className="font-medium">{panelTitle(def)}</span>
              </div>
              <button
                type="button"
                tabIndex={-1}
                aria-label={t("window.close", { panel: panelTitle(def) })}
                title={t("window.close", { panel: panelTitle(def) })}
                className="flex h-5 w-5 items-center justify-center rounded-sm text-fg-muted opacity-0 hover:bg-hover hover:text-fg focus-visible:opacity-100 group-hover:opacity-100"
                onClick={() => closePanel(id)}
              >
                <CloseIcon size={12} aria-hidden />
              </button>
            </div>
          );
        })}
      </div>
      <div
        role="tabpanel"
        className={`relative flex min-h-0 flex-1 flex-col ${active?.transparent ? "" : "bg-surface"}`}
      >
        {active && <PanelContent panel={active} />}
      </div>
    </section>
  );
});

/** Rectangle qui montre où le panneau sera déposé, et le nom du panneau sous le pointeur. */
function DropOverlay() {
  const { t } = useTranslation();
  const drag = useStore(dragStore);
  usePanelTitles();
  const [cursor, setCursor] = useState<string>("");
  useEffect(() => {
    // Curseur « déplacer » sur toute la page pendant le glissement.
    const next = drag ? "grabbing" : "";
    if (next !== cursor) {
      document.body.style.cursor = next;
      setCursor(next);
    }
  }, [drag, cursor]);
  if (!drag) return null;
  const def = getPanel(drag.panel);
  const target = drag.target;
  let box: { left: number; top: number; width: number; height: number } | null = null;
  if (target) {
    const r = target.rect;
    const half = { w: r.width * 0.35, h: r.height * 0.35 };
    box = {
      center: { left: r.left, top: r.top, width: r.width, height: r.height },
      left: { left: r.left, top: r.top, width: half.w, height: r.height },
      right: { left: r.right - half.w, top: r.top, width: half.w, height: r.height },
      top: { left: r.left, top: r.top, width: r.width, height: half.h },
      bottom: { left: r.left, top: r.bottom - half.h, width: r.width, height: half.h },
    }[target.zone];
  }
  return (
    <div className="pointer-events-none fixed inset-0 z-40">
      {box && (
        <div
          // Aucune animation pendant un glisser (V0, moment n° 6).
          className="absolute rounded-md border-2 border-accent bg-accent/10"
          style={box}
        />
      )}
      {def && (
        <div
          className="absolute flex flex-col rounded-md bg-overlay px-2 py-1 text-sm shadow-[var(--shadow-float)]"
          style={{ left: drag.x + 12, top: drag.y + 12 }}
        >
          {panelTitle(def)}
          <span className="text-2xs text-fg-muted">{t("window.dragCancel")}</span>
        </div>
      )}
    </div>
  );
}
