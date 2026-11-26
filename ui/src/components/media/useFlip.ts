import { type RefObject, useLayoutEffect, useRef } from "react";

/**
 * FLIP : quand les éléments `[data-flip]` du conteneur changent de place (tri, filtre,
 * insertion), ils glissent de leur ancienne position vers la nouvelle au lieu de sauter.
 * `transform` seulement, 200 ms (`--dur-base`), interruptible : la nouvelle animation repart de
 * la position affichée. Rien en mouvement réduit.
 */
const DURATION_MS = 200;
const EASE = "cubic-bezier(0.23, 1, 0.32, 1)";

export function useFlip(container: RefObject<HTMLElement | null>, order: string): void {
  const previous = useRef(new Map<string, DOMRect>());
  // `order` change quand la liste (ordre ou contenu) change : on mesure alors à chaque rendu.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `order` résume l'ordre des éléments
  useLayoutEffect(() => {
    const root = container.current;
    if (!root) return;
    const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
    const next = new Map<string, DOMRect>();
    const items = [...root.querySelectorAll<HTMLElement>("[data-flip]")];
    // Une animation en cours : on part de la position AFFICHÉE (interruptible, aucun saut).
    const shown = new Map<string, DOMRect>();
    for (const el of items) {
      const running = el.getAnimations?.() ?? [];
      if (running.length === 0) continue;
      shown.set(el.dataset.flip ?? "", el.getBoundingClientRect());
      for (const animation of running) animation.cancel();
    }
    for (const el of items) {
      const id = el.dataset.flip ?? "";
      const rect = el.getBoundingClientRect();
      next.set(id, rect);
      const before = shown.get(id) ?? previous.current.get(id);
      if (!before || reduced || typeof el.animate !== "function") continue;
      const dx = before.left - rect.left;
      const dy = before.top - rect.top;
      if (Math.abs(dx) < 1 && Math.abs(dy) < 1) continue;
      el.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "translate(0, 0)" }], {
        duration: DURATION_MS,
        easing: EASE,
      });
    }
    previous.current = next;
  }, [container, order]);
}
