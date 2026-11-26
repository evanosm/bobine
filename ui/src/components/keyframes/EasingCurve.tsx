import { useEffect, useRef } from "react";
import type { Easing } from "../../bindings";
import { ease, samples } from "../../project/easings";

/**
 * Tracé d'un easing (V5) : le temps en x, la progression en y. La plage verticale va de −0,6
 * à 1,6 pour laisser voir un dépassement ou une anticipation sans couper la courbe.
 */
export const Y_MIN = -0.6;
export const Y_MAX = 1.6;

export function curvePoint(t: number, v: number, w: number, h: number, pad: number) {
  const k = (v - Y_MIN) / (Y_MAX - Y_MIN);
  return { x: pad + t * (w - 2 * pad), y: pad + (1 - k) * (h - 2 * pad) };
}

export function curvePath(easing: Easing, w: number, h: number, pad: number): string {
  return samples(easing)
    .map(([t, v], i) => {
      const p = curvePoint(t, v, w, h, pad);
      return `${i === 0 ? "M" : "L"}${p.x.toFixed(1)},${p.y.toFixed(1)}`;
    })
    .join(" ");
}

function prefersReducedMotion(): boolean {
  return window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
}

/**
 * Bille qui parcourt la courbe en boucle tant que `playing` (survol d'une vignette, aperçu de
 * l'éditeur). Déplacée par `transform` seulement ; avec le mouvement réduit, elle reste posée
 * au bout de la courbe. `onProgress` reçoit la progression easée (aperçu de la vraie valeur).
 */
export function useBall(
  easing: Easing,
  playing: boolean,
  geometry: { w: number; h: number; pad: number },
  onProgress?: (value: number, t: number) => void,
) {
  const ball = useRef<SVGCircleElement>(null);
  const latest = useRef({ easing, onProgress, geometry });
  latest.current = { easing, onProgress, geometry };
  useEffect(() => {
    const place = (t: number) => {
      const { easing: e, onProgress: report, geometry: g } = latest.current;
      const v = e.type === "hold" ? (t >= 1 ? 1 : 0) : ease(e, t);
      // La boule avance le long de la courbe AU RYTHME de l'easing (elle démarre vite et freine
      // pour un « ease out ») : on la place au point de la courbe d'abscisse `v`, borné au tracé.
      // Un dépassement ou un ressort se lit dans la forme de la courbe.
      const along = Math.min(1, Math.max(0, v));
      const shown = e.type === "hold" ? v : ease(e, along);
      const p = curvePoint(along, shown, g.w, g.h, g.pad);
      ball.current?.setAttribute("transform", `translate(${p.x} ${p.y})`);
      report?.(v, t);
    };
    if (!playing || prefersReducedMotion()) {
      place(playing ? 1 : 0);
      return;
    }
    // Un aller en 900 ms, puis 350 ms de pause sur la valeur d'arrivée.
    const travel = 900;
    const pause = 350;
    const startedAt = performance.now();
    let frame = requestAnimationFrame(function tick(now) {
      const elapsed = (now - startedAt) % (travel + pause);
      place(Math.min(1, elapsed / travel));
      frame = requestAnimationFrame(tick);
    });
    return () => cancelAnimationFrame(frame);
  }, [playing]);
  return ball;
}
