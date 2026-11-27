import { useEffect, useRef, useState } from "react";
import type { Bounds } from "./graphModel";

/**
 * Cadre partagé des graphes de keyframes (valeur, vitesse) : largeur suivie et cadre qui
 * glisse vers sa cible sans saut.
 */

/** Largeur de l'élément, suivie au redimensionnement. */
export function useWidth(ref: React.RefObject<HTMLElement | null>): number {
  const [width, setWidth] = useState(320);
  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setWidth(Math.max(120, entry.contentRect.width));
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [ref]);
  return width;
}

/** Cadre affiché qui rejoint la cible en ~120 ms (approche exponentielle), interruptible. */
export function useSmoothBounds(target: Bounds, frozen: boolean): Bounds {
  const [shown, setShown] = useState(target);
  const current = useRef(target);
  const key = `${target.t0}|${target.t1}|${target.v0}|${target.v1}`;
  // biome-ignore lint/correctness/useExhaustiveDependencies: `key` résume la cible
  useEffect(() => {
    if (frozen) return;
    const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    if (reduced) {
      current.current = target;
      setShown(target);
      return;
    }
    let frame = 0;
    let last = performance.now();
    const tick = (now: number) => {
      const k = 1 - Math.exp(-(now - last) / 40);
      last = now;
      const c = current.current;
      const next = {
        t0: c.t0 + (target.t0 - c.t0) * k,
        t1: c.t1 + (target.t1 - c.t1) * k,
        v0: c.v0 + (target.v0 - c.v0) * k,
        v1: c.v1 + (target.v1 - c.v1) * k,
      };
      const done =
        Math.abs(next.t0 - target.t0) + Math.abs(next.t1 - target.t1) <
          (target.t1 - target.t0) * 1e-3 &&
        Math.abs(next.v0 - target.v0) + Math.abs(next.v1 - target.v1) <
          (target.v1 - target.v0) * 1e-3;
      current.current = done ? target : next;
      setShown(current.current);
      if (!done) frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [key, frozen]);
  return shown;
}
