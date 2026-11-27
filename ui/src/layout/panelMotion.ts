import { useReducedMotion } from "motion/react";
import { DUR, EASE_OUT } from "../styles/motion";

/**
 * Entrée et sortie d'un élément de la coquille qui glisse (bibliothèque, Inspector, tiroir,
 * conversation de l'agent, pastille) : ease-out en `--dur-slide` à l'entrée, sortie plus courte.
 * Jamais de ressort ni de rebond dans l'interface (refonte Scène, 2026-11-27). Avec
 * `prefers-reduced-motion`, un simple fondu de `--dur-fast` dans les deux sens, sans déplacement.
 */
export function useSlideMotion({
  x = 0,
  scale = 1,
}: {
  /** Décalage de départ en pixels (négatif = depuis la gauche). */
  x?: number;
  /** Échelle de départ (0,96 à 0,98 pour une entrée depuis un déclencheur). */
  scale?: number;
}) {
  const reduced = useReducedMotion() ?? false;
  const fade = { duration: DUR.fast, ease: EASE_OUT };
  if (reduced) {
    return {
      initial: { opacity: 0 },
      animate: { opacity: 1, transition: fade },
      exit: { opacity: 0, transition: fade },
    };
  }
  const away = { opacity: 0, x, scale };
  return {
    initial: away,
    animate: { opacity: 1, x: 0, scale: 1, transition: { duration: DUR.slide, ease: EASE_OUT } },
    exit: { ...away, transition: fade },
  };
}
