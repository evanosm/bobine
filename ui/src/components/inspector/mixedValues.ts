/**
 * Valeur commune d'une sélection multiple (Inspector) : la même pour tous les clips, ou « mêlée »
 * quand elles diffèrent. Une valeur encore inconnue (Rust n'a pas répondu) n'est ni l'une ni
 * l'autre : le champ attend, sans afficher « Mixte ».
 */
export type Shared = { value: number | null; mixed: boolean };

const EPSILON = 1e-4;

export function sharedValue(values: (number | null)[]): Shared {
  const first = values[0] ?? null;
  if (first === null || values.some((v) => v === null)) return { value: null, mixed: false };
  const same = values.every((v) => v !== null && Math.abs(v - first) < EPSILON);
  return same ? { value: first, mixed: false } : { value: null, mixed: true };
}

/** Même règle pour un réglage qui n'est pas un nombre (interrupteur, choix) : `null` si mêlé. */
export function sharedChoice<T>(values: T[]): T | null {
  const [first] = values;
  return values.length > 0 && values.every((v) => v === first) ? (first ?? null) : null;
}
