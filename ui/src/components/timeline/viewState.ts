import { createStore, useStore } from "../../lib/store";
import { playheadStore } from "../../project/playhead";
import { type View, xToTime, zoomAnchor, zoomAround } from "./geometry";

/**
 * État d'affichage de la timeline (zoom, défilement, outil, magnétisme, hauteurs de pistes,
 * piste cible). Jamais dans le projet (knowledge/04).
 */
export type Tool = "select" | "blade" | "roll" | "slip" | "slide";

export type TimelineViewState = {
  view: View;
  tool: Tool;
  snapping: boolean;
  /** Hauteur réglée par piste (pixels). Absente = hauteur par défaut. */
  heights: Record<string, number>;
  /** Piste vidéo cible de l'insertion / l'écrasement depuis le panneau Médias. */
  target: string | null;
  /** Points d'entrée et de sortie (I / O), en secondes : plage d'export possible. */
  inPoint: number | null;
  outPoint: number | null;
  /** Largeur de la zone des clips (pixels), pour « ajuster à la fenêtre ». */
  width: number;
  /** Ligne d'opacité sur les clips vidéo (option d'affichage, V4). */
  showOpacity: boolean;
  /** Clips dont les lignes de propriétés animées sont dépliées sous le clip (V5). */
  expanded: string[];
};

export const timelineStore = createStore<TimelineViewState>({
  view: { pxPerSecond: 40, scrollX: 0, scrollY: 0 },
  tool: "select",
  snapping: true,
  heights: {},
  target: null,
  inPoint: null,
  outPoint: null,
  width: 800,
  showOpacity: false,
  expanded: [],
});

export function useTimelineView(): TimelineViewState {
  return useStore(timelineStore);
}

/** Vue appliquée tout de suite (geste direct : trackpad, barre de défilement, suivi de lecture). */
export function setView(change: (view: View) => View): void {
  stopViewAnimation();
  timelineStore.set((s) => ({ ...s, view: change(s.view) }));
}

export function setTool(tool: Tool): void {
  timelineStore.set((s) => ({ ...s, tool }));
}

/**
 * Glissement de la vue vers une cible (audit du 2026-11-24, « aucun saut ») : cran de molette,
 * raccourcis de zoom, ajuster à la fenêtre. Approche exponentielle (~120 ms), interruptible :
 * un nouveau cran part de la CIBLE en cours (les crans s'additionnent) et la vue repart d'où
 * elle est. `anchorX` : abscisse qui garde le même instant pendant tout le zoom (pointeur ou
 * tête de lecture). Mouvement réduit : la vue saute à la cible.
 */
let animation: { target: View; anchorX: number | null; frame: number; last: number } | null = null;

/** Constante de temps du lissage (ms) : 95 % du chemin en ~3τ. */
const VIEW_TAU_MS = 40;

function stopViewAnimation(): void {
  if (animation) cancelAnimationFrame(animation.frame);
  animation = null;
}

/** Une image du glissement de `from` vers `to` (pur, testé). `k` : part du chemin à faire. */
export function stepView(from: View, to: View, k: number, anchorX: number | null): View {
  const pxPerSecond = from.pxPerSecond * (to.pxPerSecond / from.pxPerSecond) ** k;
  const scrollY = from.scrollY + (to.scrollY - from.scrollY) * k;
  const scrollX =
    anchorX == null
      ? from.scrollX + (to.scrollX - from.scrollX) * k
      : Math.max(0, xToTime(anchorX, to) - anchorX / pxPerSecond);
  return { ...from, pxPerSecond, scrollX, scrollY };
}

function reducedMotion(): boolean {
  return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

export function animateView(change: (target: View) => View, anchorX: number | null = null): void {
  const current = timelineStore.get().view;
  const target = change(animation?.target ?? current);
  if (reducedMotion() || typeof requestAnimationFrame !== "function") {
    stopViewAnimation();
    timelineStore.set((s) => ({ ...s, view: target }));
    return;
  }
  if (animation) cancelAnimationFrame(animation.frame);
  const tick = (now: number) => {
    const a = animation;
    if (!a) return;
    const dt = Math.min(64, Math.max(1, now - a.last));
    a.last = now;
    const k = 1 - Math.exp(-dt / VIEW_TAU_MS);
    const from = timelineStore.get().view;
    const next = stepView(from, a.target, k, a.anchorX);
    const done =
      Math.abs(Math.log(a.target.pxPerSecond / next.pxPerSecond)) < 0.002 &&
      Math.abs((a.target.scrollX - next.scrollX) * next.pxPerSecond) < 0.5 &&
      Math.abs(a.target.scrollY - next.scrollY) < 0.5;
    timelineStore.set((s) => ({ ...s, view: done ? a.target : next }));
    if (done) animation = null;
    else a.frame = requestAnimationFrame(tick);
  };
  animation = {
    target,
    anchorX,
    last: performance.now(),
    frame: requestAnimationFrame(tick),
  };
}

/** Zoom centré sur la tête de lecture (V0), ou sur le milieu si elle est hors champ. */
export function zoomAtPlayhead(factor: number): void {
  const { width, view } = timelineStore.get();
  const anchor = zoomAnchor(view, playheadStore.get().seconds, width);
  animateView((v) => zoomAround(v, factor, anchor), anchor);
}

/** Zoom autour de l'abscisse `anchorX`, lissé (cran de molette). */
export function zoomAtX(factor: number, anchorX: number): void {
  animateView((v) => zoomAround(v, factor, anchorX), anchorX);
}

/** Chevron du clip (V5) : déplie ou replie ses lignes de propriétés animées. */
export function toggleExpanded(clipIds: string[]): void {
  timelineStore.set((s) => {
    const open = clipIds.every((id) => s.expanded.includes(id));
    const expanded = open
      ? s.expanded.filter((id) => !clipIds.includes(id))
      : [...new Set([...s.expanded, ...clipIds])];
    return { ...s, expanded };
  });
}
