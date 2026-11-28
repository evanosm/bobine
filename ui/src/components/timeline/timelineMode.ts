import { animate } from "motion/react";
import { createStore, useStore } from "../../lib/store";
import { projectStore, useProject } from "../../project/useProject";
import { DUR, EASE_OUT } from "../../styles/motion";

/**
 * Deux modes de la timeline (Scène, 0.6.1) : la BANDE (défaut, panneau de 260 px, toute la
 * séquence d'un coup d'œil) et les PISTES (la timeline de montage précis, panneau plus haut :
 * la scène se réduit sans disparaître). Choisis par le segmenté de l'en-tête, la poignée du bord
 * haut ou `timeline.toggleMode` (⌘5).
 *
 * - Le mode est gardé par projet sur la machine (`localStorage`), jamais dans le projet.
 * - En Bande, le panneau a une hauteur fixe ; en Pistes, la part du séparateur du layout (comme
 *   avant). `DockLayout` lit `dockHeight` pour poser la hauteur du panneau.
 * - Pendant le geste de la poignée puis la pose (ease-out, aucun ressort), la hauteur est en
 *   pixels dans `liveHeightStore` ; `null` hors geste.
 */
export type TimelineMode = "band" | "tracks";

export const BAND_HEIGHT = 260;
/** Hauteur mini pendant le geste (en dessous, la bande serait écrasée). */
const MIN_DRAG = 200;

const PREFIX = "bobine.timelineMode.";
const modes = createStore<Record<string, TimelineMode>>({});
export const liveHeightStore = createStore<number | null>(null);

function readMode(project: string): TimelineMode {
  const known = modes.get()[project];
  if (known) return known;
  try {
    return localStorage.getItem(PREFIX + project) === "tracks" ? "tracks" : "band";
  } catch {
    return "band";
  }
}

export function timelineMode(): TimelineMode {
  const project = projectStore.get().project?.id;
  return project ? readMode(project) : "band";
}

export function useTimelineMode(): TimelineMode {
  const all = useStore(modes);
  const project = useProject()?.id;
  return project ? (all[project] ?? readMode(project)) : "band";
}

function storeMode(mode: TimelineMode): void {
  const project = projectStore.get().project?.id;
  if (!project) return;
  modes.set((s) => ({ ...s, [project]: mode }));
  try {
    localStorage.setItem(PREFIX + project, mode);
  } catch {
    // Mémoire de confort seulement.
  }
}

/** Mode le plus proche d'une hauteur relâchée. */
export function nearestMode(height: number, tracksHeight: number): TimelineMode {
  return Math.abs(height - BAND_HEIGHT) <= Math.abs(height - tracksHeight) ? "band" : "tracks";
}

/** Hauteur suivie pendant le geste : le pointeur monte, le panneau grandit (sans délai). */
export function dragHeight(startHeight: number, dy: number, maxHeight: number): number {
  return Math.round(Math.min(maxHeight, Math.max(MIN_DRAG, startHeight - dy)));
}

/**
 * Le panneau de la timeline posé par `DockLayout` (`data-timeline-dock`), sa hauteur, celle des
 * Pistes (part du séparateur, `data-tracks-share`) et la hauteur utile de la colonne.
 */
export function dockMetrics(): { height: number; tracks: number; max: number } | null {
  const dock = document.querySelector<HTMLElement>("[data-timeline-dock]");
  const column = dock?.parentElement;
  if (!dock || !column) return null;
  const total = column.getBoundingClientRect().height;
  const share = Number(dock.dataset.tracksShare ?? "0.5");
  return {
    height: dock.getBoundingClientRect().height,
    tracks: Math.max(BAND_HEIGHT + 40, Math.round(total * share)),
    max: Math.round(total * 0.85),
  };
}

let running: { stop: () => void } | null = null;

/**
 * Pose le panneau sur `mode` depuis la hauteur `from` (pixels) : ease-out en `--dur-slide`,
 * sans ressort ; d'un coup avec `prefers-reduced-motion` ou hors de l'écran.
 */
export function settleMode(mode: TimelineMode, from: number | null = null): void {
  running?.stop();
  running = null;
  const metrics = dockMetrics();
  const start = from ?? metrics?.height ?? null;
  const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
  storeMode(mode);
  if (!metrics || start == null || reduced) {
    liveHeightStore.set(null);
    return;
  }
  const target = mode === "band" ? BAND_HEIGHT : metrics.tracks;
  liveHeightStore.set(start);
  running = animate(start, target, {
    duration: DUR.slide,
    ease: [...EASE_OUT],
    onUpdate: (h) => liveHeightStore.set(Math.round(h)),
    onComplete: () => {
      running = null;
      liveHeightStore.set(null);
    },
  });
}

/** Geste en cours : la poignée remplace toute pose en cours. */
export function holdHeight(height: number): void {
  running?.stop();
  running = null;
  liveHeightStore.set(height);
}

export function toggleTimelineMode(): void {
  settleMode(timelineMode() === "band" ? "tracks" : "band");
}
