/** Un morceau d'extrait, surligné s'il correspond à la recherche. */
export type Part = { text: string; match: boolean };

/**
 * Découpe un extrait autour de chaque occurrence de la requête (sans tenir compte de la casse)
 * pour la surligner. Requête vide ou absente : l'extrait entier, non surligné.
 */
export function highlightParts(text: string, query: string): Part[] {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return [{ text, match: false }];
  const haystack = text.toLocaleLowerCase();
  // La casse ne change pas la longueur ici : sinon les positions ne correspondraient plus.
  if (haystack.length !== text.length) return [{ text, match: false }];
  const parts: Part[] = [];
  let from = 0;
  for (let at = haystack.indexOf(needle); at >= 0; at = haystack.indexOf(needle, from)) {
    if (at > from) parts.push({ text: text.slice(from, at), match: false });
    parts.push({ text: text.slice(at, at + needle.length), match: true });
    from = at + needle.length;
  }
  if (from < text.length) parts.push({ text: text.slice(from), match: false });
  return parts;
}
