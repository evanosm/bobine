import { score } from "../palette/categories";

/** Ce qu'une vignette offre à la recherche : son nom affiché et des mots voisins (synonymes, anglais). */
export type Searchable<T> = { item: T; label: string; extra: string };

/**
 * Vignettes qui répondent à une recherche du panneau Effets, les plus pertinentes d'abord (même
 * barème que la palette : début du nom, début de mot, contenu, puis mots voisins), l'ordre du
 * panneau à égalité. Recherche vide : tout, dans l'ordre.
 */
export function searchTiles<T>(query: string, entries: readonly Searchable<T>[]): T[] {
  if (!query.trim()) return entries.map((e) => e.item);
  return entries
    .map((e, index) => ({ item: e.item, index, rank: score(query, e.label, e.extra) }))
    .filter((e): e is { item: T; index: number; rank: number } => e.rank !== null)
    .sort((a, b) => a.rank - b.rank || a.index - b.index)
    .map((e) => e.item);
}
