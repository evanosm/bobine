import { useEffect, useRef, useState } from "react";

/**
 * Valeur AFFICHÉE qui rejoint sa cible sans saut (audit 2026-11-24, « fluidité ») : approche
 * exponentielle par requestAnimationFrame (~`ms` pour couvrir l'essentiel du chemin). Une nouvelle
 * cible repart de la valeur EN COURS. Pour ce qui DÉCOULE d'un geste (vumètres, curseurs mis à
 * jour par la correction automatique), jamais pour ce qui suit la main.
 */
export function easeToward(current: number, target: number, dtMs: number, ms: number): number {
  if (ms <= 0) return target;
  const k = 1 - Math.exp(-dtMs / (ms / 3));
  const next = current + (target - current) * k;
  return Math.abs(target - next) < 1e-4 ? target : next;
}

function reducedMotion(): boolean {
  try {
    return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  } catch {
    return false;
  }
}

export function useEased(target: number, ms = 120, enabled = true): number {
  const [shown, setShown] = useState(target);
  const current = useRef(target);
  useEffect(() => {
    if (!enabled || reducedMotion()) {
      current.current = target;
      setShown(target);
      return;
    }
    let frame = 0;
    let last = performance.now();
    const step = (now: number) => {
      current.current = easeToward(current.current, target, now - last, ms);
      last = now;
      setShown(current.current);
      if (current.current !== target) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [target, ms, enabled]);
  return shown;
}
