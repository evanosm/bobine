import { createStore } from "../../lib/store";

/**
 * Retour après un dépôt ou un déplacement : les clips qui viennent d'arriver s'entourent d'un
 * contour d'accent qui s'efface en `LANDED_MS`. Pur affichage, une seule fois par geste ; rien
 * ne tourne au repos. Rien avec reduced-motion.
 */
export const LANDED_MS = 700;

export type Landed = { ids: ReadonlySet<string>; startedAt: number };

export const landedStore = createStore<Landed | null>(null);

/** Les clips `ids` (et leurs clips liés, `<id>.a1`…) viennent d'être posés. */
export function markLanded(ids: string[]): void {
  if (ids.length === 0) return;
  if (window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) return;
  landedStore.set({ ids: new Set(ids), startedAt: performance.now() });
}

/** Le clip fait-il partie des clips posés (lui-même ou un clip lié dérivé de son id) ? */
export function isLanded(landed: Landed | null, clipId: string): boolean {
  if (!landed) return false;
  if (landed.ids.has(clipId)) return true;
  const dot = clipId.lastIndexOf(".");
  return dot > 0 && landed.ids.has(clipId.slice(0, dot));
}

/** Avancement de 0 à 1 ; décroissance rapide au début (ease-out), comme les tokens. */
export function landedProgress(elapsedMs: number): number {
  const t = Math.min(1, Math.max(0, elapsedMs / LANDED_MS));
  return 1 - (1 - t) ** 3;
}
