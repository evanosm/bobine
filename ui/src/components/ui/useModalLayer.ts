import { type KeyboardEvent, useEffect, useRef } from "react";

/**
 * Couche de pointage plein écran (choisir un clip, un calque) : le focus entre dans la couche à
 * son ouverture, Tab n'en sort pas (Échap est la seule sortie au clavier) et le focus revient
 * où il était à la fermeture. Pas d'`inert` sur le reste : la couche doit pouvoir lire
 * l'élément visé dessous (`elementFromPoint`), que `inert` rendrait introuvable.
 */
export function useModalLayer<T extends HTMLElement>(active: boolean) {
  const layer = useRef<T>(null);
  useEffect(() => {
    if (!active) return;
    const before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    layer.current?.focus({ preventScroll: true });
    return () => before?.focus({ preventScroll: true });
  }, [active]);
  const trapTab = (event: KeyboardEvent<T>) => {
    if (event.key === "Tab") event.preventDefault();
  };
  return { layer, trapTab };
}
