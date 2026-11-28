import { createStore } from "../../lib/store";

/**
 * Zoom et déplacement de l'image dans le viewer, comme dans les autres logiciels de montage :
 * « Ajuster » par défaut, ou un zoom en pourcentage (100 % = un pixel de la séquence par pixel
 * physique de l'écran) avec un décalage. Pur : la même géométrie sert à wgpu (cadre envoyé au
 * moteur), aux poignées de l'overlay et au mode sélection de l'agent.
 */
export type ViewerView = {
  /** `null` = ajusté au panneau ; sinon pixels physiques par pixel de séquence. */
  zoom: number | null;
  /** Décalage du centre de l'image par rapport au centre du panneau (pixels CSS). */
  pan: { x: number; y: number };
};

export type Rect = { x: number; y: number; width: number; height: number };
export type Size = { width: number; height: number };

export const FIT_VIEW: ViewerView = { zoom: null, pan: { x: 0, y: 0 } };

/** Paliers du menu et des raccourcis. */
export const ZOOM_STEPS = [0.1, 0.25, 0.5, 0.75, 1, 1.5, 2, 3, 4];

/** wgpu refuse un viewport plus grand que la texture maximale (8192 px au minimum garanti). */
const MAX_FRAME_PX = 8192;
const MIN_ZOOM = 0.05;
/** Part minimale de l'image qui reste dans le panneau quand on la déplace (pixels CSS). */
const KEEP_VISIBLE = 48;

export const viewerViewStore = createStore<ViewerView>(FIT_VIEW);

/**
 * Plan de travail (0.6.2) : la toile couvre tout le panneau, barre de lecture comprise. « Ajuster »
 * laisse une marge autour du cadre (haut et côtés ; en bas, la barre posée sur la toile), pour
 * qu'on voie ce qui dépasse du cadre sans avoir à dézoomer. Pixels CSS.
 */
export const FIT_INSET = { side: 24, top: 24, bottom: 72 };

/** Marges de « Ajuster », réduites dans un panneau trop petit pour les porter. */
function fitInset(area: Size) {
  const k = Math.min(1, area.width / 400, area.height / 400);
  return { side: FIT_INSET.side * k, top: FIT_INSET.top * k, bottom: FIT_INSET.bottom * k };
}

/** Centre du cadre en mode « Ajuster » : celui de la zone laissée libre par les marges. */
function fitCenter(area: Rect): { x: number; y: number } {
  const inset = fitInset(area);
  return {
    x: area.x + area.width / 2,
    y: area.y + inset.top + (area.height - inset.top - inset.bottom) / 2,
  };
}

/** Zoom qui ajuste la séquence au panneau, en pixels physiques par pixel de séquence. */
export function fitZoom(area: Size, canvas: Size, dpr: number): number {
  if (canvas.width <= 0 || canvas.height <= 0) return 1;
  const inset = fitInset(area);
  const width = Math.max(1, area.width - 2 * inset.side);
  const height = Math.max(1, area.height - inset.top - inset.bottom);
  return Math.min(width / canvas.width, height / canvas.height) * dpr;
}

/** Zoom effectif (le mode « Ajuster » donne son pourcentage du moment). */
export function zoomOf(view: ViewerView, area: Size, canvas: Size, dpr: number): number {
  return view.zoom ?? fitZoom(area, canvas, dpr);
}

function clampZoom(zoom: number, canvas: Size): number {
  const max = MAX_FRAME_PX / Math.max(1, canvas.width, canvas.height);
  return Math.min(Math.max(zoom, MIN_ZOOM), max);
}

/** Rectangle de l'image de la séquence dans le panneau `area` (pixels CSS). */
export function frameRect(area: Rect, canvas: Size, view: ViewerView, dpr: number): Rect {
  const zoom = zoomOf(view, area, canvas, dpr);
  const width = (canvas.width * zoom) / dpr;
  const height = (canvas.height * zoom) / dpr;
  const center = fitCenter(area);
  return {
    x: center.x - width / 2 + view.pan.x,
    y: center.y - height / 2 + view.pan.y,
    width,
    height,
  };
}

/** Garde au moins `KEEP_VISIBLE` pixels de l'image dans le panneau. */
function clampPan(pan: { x: number; y: number }, area: Size, frame: Size) {
  const limitX = Math.max(0, (area.width + frame.width) / 2 - KEEP_VISIBLE);
  const limitY = Math.max(0, (area.height + frame.height) / 2 - KEEP_VISIBLE);
  return {
    x: Math.min(Math.max(pan.x, -limitX), limitX),
    y: Math.min(Math.max(pan.y, -limitY), limitY),
  };
}

/**
 * Zoom vers `zoom` en gardant immobile le point `at` (pixels CSS, repère de la fenêtre) :
 * ce qui est sous le pointeur reste sous le pointeur. Sans `at`, autour du centre du panneau.
 */
export function zoomTo(
  view: ViewerView,
  area: Rect,
  canvas: Size,
  dpr: number,
  zoom: number,
  at?: { x: number; y: number },
): ViewerView {
  const from = zoomOf(view, area, canvas, dpr);
  const to = clampZoom(zoom, canvas);
  const ratio = to / from;
  // Position du point par rapport au centre du panneau, puis par rapport au centre de l'image.
  const center = fitCenter(area);
  const px = (at?.x ?? center.x) - center.x;
  const py = (at?.y ?? center.y) - center.y;
  const pan = {
    x: px - (px - view.pan.x) * ratio,
    y: py - (py - view.pan.y) * ratio,
  };
  const frame = { width: (canvas.width * to) / dpr, height: (canvas.height * to) / dpr };
  return { zoom: to, pan: clampPan(pan, area, frame) };
}

/** Déplace l'image de `dx`, `dy` pixels CSS (en mode « Ajuster », à partir de son zoom). */
export function panBy(
  view: ViewerView,
  area: Rect,
  canvas: Size,
  dpr: number,
  dx: number,
  dy: number,
): ViewerView {
  const zoom = zoomOf(view, area, canvas, dpr);
  const frame = { width: (canvas.width * zoom) / dpr, height: (canvas.height * zoom) / dpr };
  return {
    zoom,
    pan: clampPan({ x: view.pan.x + dx, y: view.pan.y + dy }, area, frame),
  };
}

/** Palier suivant (`direction` = 1) ou précédent (-1) à partir du zoom du moment. */
export function steppedZoom(current: number, direction: 1 | -1): number {
  const eps = 1e-3;
  if (direction > 0) return ZOOM_STEPS.find((z) => z > current + eps) ?? current;
  return [...ZOOM_STEPS].reverse().find((z) => z < current - eps) ?? current;
}

/** Panneau du viewer affiché : sa zone (pixels CSS) et la taille de l'image montrée. */
type Surface = { area: () => Rect | null; canvas: () => Size | null };
let surface: Surface | null = null;

/** Le viewer monté s'enregistre ; les actions de zoom (clavier, menu) passent par lui. */
export function registerViewerSurface(next: Surface): () => void {
  surface = next;
  return () => {
    if (surface === next) surface = null;
  };
}

function withSurface(change: (area: Rect, canvas: Size, dpr: number) => ViewerView): void {
  const area = surface?.area();
  const canvas = surface?.canvas();
  if (!area || !canvas) return;
  viewerViewStore.set(change(area, canvas, window.devicePixelRatio));
}

/**
 * Zoom lissé (2026-11-24, « pas de sauts ») : le store garde la vue AFFICHÉE (wgpu, poignées et
 * mode sélection la lisent), qui rejoint sa cible par une approche exponentielle (~100 ms). Un
 * nouveau geste repart de la vue en cours, jamais d'un retour au début. Avec un point d'ancrage
 * (pointeur), le pan est recalculé à chaque image depuis la vue de départ : ce qui est sous le
 * pointeur y reste pendant tout le mouvement.
 */
const ZOOM_TAU_MS = 55;
type ViewAnim = { raf: number; targetZoom: number | null };
let anim: ViewAnim | null = null;

function reducedMotion(): boolean {
  return typeof window.matchMedia === "function"
    ? window.matchMedia("(prefers-reduced-motion: reduce)").matches
    : false;
}

export function cancelViewAnimation(): void {
  if (anim) cancelAnimationFrame(anim.raf);
  anim = null;
}

/** Zoom visé par l'animation en cours (pour enchaîner des crans de molette), sinon `null`. */
function pendingZoom(): number | null {
  return anim?.targetZoom ?? null;
}

/**
 * Anime la vue vers `targetZoom` (`null` = Ajuster). Avec `at` : ancré sous ce point ; sans :
 * le décalage rejoint `targetPan` (centre par défaut).
 */
function animateView(
  area: Rect,
  canvas: Size,
  targetZoom: number | null,
  at?: { x: number; y: number },
): void {
  const dpr = window.devicePixelRatio;
  const base = viewerViewStore.get();
  const from = zoomOf(base, area, canvas, dpr);
  const to = targetZoom === null ? fitZoom(area, canvas, dpr) : clampZoom(targetZoom, canvas);
  const final = (): ViewerView =>
    targetZoom === null
      ? FIT_VIEW
      : at
        ? zoomTo(base, area, canvas, dpr, to, at)
        : zoomTo(FIT_VIEW, area, canvas, dpr, to);
  cancelViewAnimation();
  if (reducedMotion() || Math.abs(Math.log(to / from)) < 1e-4) {
    viewerViewStore.set(final());
    return;
  }
  const target = final();
  const start = performance.now();
  const state: ViewAnim = { raf: 0, targetZoom: to };
  anim = state;
  const step = (now: number) => {
    if (anim !== state) return;
    const s = 1 - Math.exp(-(now - start) / ZOOM_TAU_MS);
    if (s > 0.995) {
      anim = null;
      viewerViewStore.set(target);
      return;
    }
    const zoom = from * (to / from) ** s;
    const view = at
      ? zoomTo(base, area, canvas, dpr, zoom, at)
      : {
          ...zoomTo(FIT_VIEW, area, canvas, dpr, zoom),
          pan: {
            x: base.pan.x + (target.pan.x - base.pan.x) * s,
            y: base.pan.y + (target.pan.y - base.pan.y) * s,
          },
        };
    viewerViewStore.set(view);
    state.raf = requestAnimationFrame(step);
  };
  state.raf = requestAnimationFrame(step);
}

function withArea(change: (area: Rect, canvas: Size) => void): void {
  const area = surface?.area();
  const canvas = surface?.canvas();
  if (area && canvas) change(area, canvas);
}

/** Palier de zoom suivant (1) ou précédent (-1), autour du centre. */
export function stepViewerZoom(direction: 1 | -1): void {
  withArea((area, canvas) => {
    const dpr = window.devicePixelRatio;
    const current = pendingZoom() ?? zoomOf(viewerViewStore.get(), area, canvas, dpr);
    animateView(area, canvas, steppedZoom(current, direction));
  });
}

/** Zoom donné (1 = 100 %), autour du centre, ou `null` pour ajuster au panneau. */
export function setViewerZoom(zoom: number | null): void {
  withArea((area, canvas) => animateView(area, canvas, zoom));
  if (!surface) viewerViewStore.set(FIT_VIEW);
}

/** Zoom à la molette ou au pincement, autour du pointeur. */
export function zoomViewerAt(factor: number, at: { x: number; y: number }): void {
  withArea((area, canvas) => {
    const dpr = window.devicePixelRatio;
    const current = pendingZoom() ?? zoomOf(viewerViewStore.get(), area, canvas, dpr);
    animateView(area, canvas, current * factor, at);
  });
}

/** Déplacement à la molette, au trackpad ou au clic central. Rien en mode « Ajuster ». */
export function panViewer(dx: number, dy: number): void {
  if (viewerViewStore.get().zoom === null) return;
  // La main reprend la main : le déplacement suit le pointeur sans retard, l'animation s'arrête.
  cancelViewAnimation();
  withSurface((area, canvas, dpr) => panBy(viewerViewStore.get(), area, canvas, dpr, dx, dy));
}
