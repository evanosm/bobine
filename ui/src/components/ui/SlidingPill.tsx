import { type RefObject, useLayoutEffect, useRef } from "react";

/**
 * Pastille qui glisse sous l'élément actif d'un groupe d'onglets ou d'un contrôle segmenté
 * (refonte des animations). Le conteneur est `relative` ; l'actif porte `aria-selected`,
 * `aria-checked` ou `aria-pressed`. Seule la translation est animée (règle de mouvement du projet), et la
 * pastille n'anime pas sa première position, pour ne pas glisser depuis le bord à l'affichage.
 */
export function SlidingPill({
  container,
  active,
  className = "bg-neutral-700 shadow-[var(--shadow-control)]",
}: {
  container: RefObject<HTMLElement | null>;
  /** Valeur active : la pastille se replace quand elle change. */
  active: unknown;
  className?: string | undefined;
}) {
  const pill = useRef<HTMLSpanElement>(null);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `active` déclenche la mesure
  useLayoutEffect(() => {
    const box = container.current;
    const element = pill.current;
    if (!box || !element) return;
    const place = () => {
      const target = box.querySelector<HTMLElement>(
        '[aria-selected="true"], [aria-checked="true"], [aria-pressed="true"]',
      );
      if (!target) {
        element.style.opacity = "0";
        return;
      }
      element.style.opacity = "1";
      element.style.height = `${target.offsetHeight}px`;
      element.style.top = `${target.offsetTop}px`;
      element.style.width = `${target.offsetWidth}px`;
      element.style.transform = `translateX(${target.offsetLeft}px)`;
    };
    place();
    // Première position posée sans transition, puis les suivantes glissent.
    requestAnimationFrame(() => element.setAttribute("data-ready", ""));
    const observer = new ResizeObserver(place);
    observer.observe(box);
    return () => observer.disconnect();
  }, [active, container]);

  return (
    <span
      ref={pill}
      aria-hidden
      className={`pointer-events-none absolute left-0 rounded-md opacity-0 data-[ready]:transition-transform data-[ready]:duration-(--dur-base) data-[ready]:ease-(--ease-out) ${className}`}
    />
  );
}
