/** Lignes de l'historique réellement rendues : celles qui se voient, plus une marge. */
export type RowWindow = { start: number; end: number };

/**
 * Fenêtre de lignes de hauteur fixe visibles dans une liste défilante (virtualisation simple :
 * des milliers d'étapes ne font que quelques dizaines de lignes dans le DOM). `end` exclu.
 */
export function visibleRows(
  scrollTop: number,
  viewport: number,
  count: number,
  rowHeight: number,
  overscan = 10,
): RowWindow {
  const first = Math.floor(Math.max(0, scrollTop) / rowHeight);
  const shown = Math.ceil(Math.max(0, viewport) / rowHeight) + 1;
  return {
    start: Math.max(0, first - overscan),
    end: Math.min(count, first + shown + overscan),
  };
}

/** Défilement qui montre la ligne `index` en bougeant le moins possible (comme `nearest`). */
export function scrollToShow(
  index: number,
  scrollTop: number,
  viewport: number,
  rowHeight: number,
): number {
  const top = index * rowHeight;
  if (top < scrollTop) return top;
  if (top + rowHeight > scrollTop + viewport) return top + rowHeight - viewport;
  return scrollTop;
}
