/**
 * Partage structurel (T2) : renvoie `next`, mais chaque partie égale en valeur à celle de
 * `previous` est remplacée par l'objet de `previous`. Le projet arrive de Rust en JSON complet à
 * chaque geste ; sans ce partage, chaque clip, piste et média change de référence et tous les
 * composants qui en lisent un se re-rendent. Avec lui, seules les parties modifiées changent.
 *
 * Valeurs JSON seulement (objets simples, tableaux, nombres, textes, booléens, null).
 */
export function structuralShare<T>(previous: T, next: T): T {
  return share(previous, next) as T;
}

function share(previous: unknown, next: unknown): unknown {
  if (Object.is(previous, next)) return previous;
  if (Array.isArray(previous) && Array.isArray(next)) {
    let same = previous.length === next.length;
    const shared = next.map((item, i) => {
      const kept = i < previous.length ? share(previous[i], item) : item;
      if (kept !== previous[i]) same = false;
      return kept;
    });
    return same ? previous : shared;
  }
  if (isPlainObject(previous) && isPlainObject(next)) {
    const previousKeys = Object.keys(previous);
    const nextKeys = Object.keys(next);
    let same = previousKeys.length === nextKeys.length;
    const shared: Record<string, unknown> = {};
    for (const key of nextKeys) {
      const kept = key in previous ? share(previous[key], next[key]) : next[key];
      if (kept !== previous[key]) same = false;
      shared[key] = kept;
    }
    return same ? previous : shared;
  }
  return next;
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
