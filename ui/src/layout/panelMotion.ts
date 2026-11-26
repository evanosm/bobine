import { useReducedMotion } from "motion/react";
import { DUR, EASE_OUT } from "../styles/motion";
import { SPRING, type SpringName } from "../styles/springs";

/**
 * Entrée et sortie d'un élément de la coquille qui glisse (bibliothèque, Inspector, tiroir,
 * conversation de l'agent, pastille) : ressort à l'entrée, sortie plus courte en ease-out
 * (charte native, docs/ux-refonte/direction.md § 4). Avec `prefers-reduced-motion`, un simple
 * fondu de `--dur-fast` dans les deux sens, sans déplacement.
 */
export function useSlideMotion({
  x = 0,
  scale = 1,
  spring = "panel",
}: {
  /** Décalage de départ en pixels (négatif = depuis la gauche). */
  x?: number;
  /** Échelle de départ (0,96 à 0,98 pour une entrée depuis un déclencheur). */
  scale?: number;
  spring?: SpringName;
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
    animate: { opacity: 1, x: 0, scale: 1, transition: SPRING[spring] },
    exit: { ...away, transition: fade },
  };
}
