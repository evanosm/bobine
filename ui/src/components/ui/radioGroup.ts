import type { KeyboardEvent } from "react";

/**
 * Clavier d'un groupe `role="radiogroup"` (patron ARIA) : flèches et Début / Fin déplacent le
 * focus ET le choix, un seul arrêt de tabulation (`radioTabIndex`). À poser sur le conteneur.
 */
export function radioKeyDown(event: KeyboardEvent<HTMLElement>): void {
  const keys: Record<string, number> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 };
  const radios = Array.from(
    event.currentTarget.querySelectorAll<HTMLElement>('[role="radio"]:not(:disabled)'),
  );
  const current = radios.indexOf(document.activeElement as HTMLElement);
  if (current < 0 || radios.length === 0) return;
  let next: number;
  if (event.key === "Home") next = 0;
  else if (event.key === "End") next = radios.length - 1;
  else if (event.key in keys)
    next = (current + (keys[event.key] ?? 0) + radios.length) % radios.length;
  else return;
  event.preventDefault();
  const target = radios[next];
  target?.focus();
  target?.click();
}

/** Tabulation mobile : le choix actif est l'arrêt ; sans choix, le premier élément. */
export function radioTabIndex(checked: boolean, groupHasChecked: boolean, first: boolean): 0 | -1 {
  return checked || (!groupHasChecked && first) ? 0 : -1;
}
