import type { ContextRef } from "../../../bindings";
import { createStore } from "../../../lib/store";
import { refKey } from "../context";
import type { Rect } from "./timelinePick";

/**
 * Mode sélection façon inspecteur des DevTools (V2) : on pointe un élément de l'interface pour
 * le donner à l'agent. Les panneaux qui dessinent leur contenu (timeline en canvas, viewer en
 * wgpu) déclarent une « surface » qui sait dire ce qui est sous un point et où se trouve une
 * référence ; les autres éléments (propriétés de l'Inspector, têtes de piste, médias) portent
 * un attribut `data-agent-ref` (référence en JSON).
 *
 * Rectangles en coordonnées de la fenêtre (pixels CSS).
 */
export type PickHit = { ref: ContextRef; rect: Rect };

export type PickSurface = {
  /** L'élément couvert par la surface (test de position). */
  element: () => HTMLElement | null;
  /** Élément sous le point ; `dragFromX` : un glisser a commencé à cette abscisse. */
  pick: (x: number, y: number, dragFromX?: number) => PickHit | null;
  /** Où est cette référence à l'écran (survol d'une puce, curseur de l'agent). */
  rectOf: (ref: ContextRef) => Rect | null;
};

const surfaces = new Set<PickSurface>();

export function registerPickSurface(surface: PickSurface): () => void {
  surfaces.add(surface);
  return () => surfaces.delete(surface);
}

export type PickerState = {
  active: boolean;
  /** Élément survolé (contour au dégradé IA et étiquette). */
  hover: PickHit | null;
};

export const pickerStore = createStore<PickerState>({ active: false, hover: null });

/** Contour montré au survol d'une puce : « de quoi parle-t-on ? ». */
export const chipHighlightStore = createStore<PickHit | null>(null);

export function startPicker(): void {
  pickerStore.set({ active: true, hover: null });
}

export function stopPicker(): void {
  pickerStore.set({ active: false, hover: null });
}

function contains(element: HTMLElement, x: number, y: number): boolean {
  const r = element.getBoundingClientRect();
  return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
}

function toRect(r: DOMRect): Rect {
  return { x: r.left, y: r.top, width: r.width, height: r.height };
}

/** Lit la référence d'un élément marqué `data-agent-ref`, ou `null`. */
export function domRef(element: Element): ContextRef | null {
  const raw = element.getAttribute("data-agent-ref");
  if (!raw) return null;
  try {
    const ref = JSON.parse(raw) as ContextRef;
    return typeof ref === "object" && ref !== null && "kind" in ref ? ref : null;
  } catch {
    return null;
  }
}

/** L'élément pointable sous (x, y). `ignore` : la couche du mode sélection elle-même. */
export function pickAt(
  x: number,
  y: number,
  dragFromX?: number,
  ignore?: HTMLElement | null,
): PickHit | null {
  if (typeof document === "undefined") return null;
  // Éléments du DOM marqués d'abord : ils sont au-dessus des surfaces dessinées.
  for (const element of document.elementsFromPoint(x, y)) {
    if (element === ignore) continue;
    const marked = element.closest("[data-agent-ref]");
    const ref = marked ? domRef(marked) : null;
    if (marked && ref) return { ref, rect: toRect(marked.getBoundingClientRect()) };
    // Un panneau dessiné (canvas) : on laisse la main aux surfaces.
    if (element instanceof HTMLCanvasElement) break;
  }
  for (const surface of surfaces) {
    const element = surface.element();
    if (element && contains(element, x, y)) {
      const hit = surface.pick(x, y, dragFromX);
      if (hit) return hit;
    }
  }
  return null;
}

/** Où se trouve une référence à l'écran : surfaces, puis éléments marqués du DOM. */
export function rectOf(ref: ContextRef): Rect | null {
  for (const surface of surfaces) {
    const rect = surface.rectOf(ref);
    if (rect) return rect;
  }
  if (typeof document === "undefined") return null;
  const key = refKey(ref);
  for (const element of document.querySelectorAll("[data-agent-ref]")) {
    const found = domRef(element);
    if (found && refKey(found) === key) return toRect(element.getBoundingClientRect());
  }
  return null;
}

/** Attribut `data-agent-ref` d'un élément du DOM pointable. */
export function agentRefAttr(ref: ContextRef): { "data-agent-ref": string } {
  return { "data-agent-ref": JSON.stringify(ref) };
}
