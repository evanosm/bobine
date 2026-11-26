import { useEffect, useRef, useState } from "react";

function reducedMotion(): boolean {
  return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/**
 * Valeurs qui glissent vers leur cible (approche exponentielle, `tauMs` ≈ durée du gros du
 * mouvement). Une nouvelle cible repart de la valeur EN COURS, jamais d'un retour au début.
 * Mouvement réduit : la valeur saute à la cible.
 */
export function useSmoothed(target: number[], tauMs = 90): number[] {
  const [shown, setShown] = useState(target);
  const current = useRef(target);
  const goal = useRef(target);
  goal.current = target;
  const key = target.join("|");

  // biome-ignore lint/correctness/useExhaustiveDependencies: `key` résume `target`
  useEffect(() => {
    if (reducedMotion()) {
      current.current = goal.current;
      setShown(goal.current);
      return;
    }
    let frame = 0;
    let last = performance.now();
    const step = (now: number) => {
      const k = 1 - Math.exp(-(now - last) / tauMs);
      last = now;
      let done = true;
      const next = current.current.map((value, i) => {
        const to = goal.current[i] ?? value;
        const moved = value + (to - value) * k;
        if (Math.abs(to - moved) > 0.001) done = false;
        return Math.abs(to - moved) > 0.001 ? moved : to;
      });
      current.current = next;
      setShown(next);
      if (!done) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [key, tauMs]);

  return shown;
}
