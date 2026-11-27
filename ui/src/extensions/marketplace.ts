import type { ExtensionKind, Listing } from "../bindings";

/**
 * Logique pure du catalogue (onglet Parcourir) : la recherche envoyée, ce que dit le bouton d'une
 * extension, ce qui est maison, l'initiale qui remplace une icône absente. Testée sans DOM
 * (`marketplace.test.ts`).
 */

export type KindFilter = "all" | ExtensionKind;

/** Arguments de `marketplaceSearch` : texte sans espaces autour, sorte `null` pour « Tout ». */
export function catalogQuery(query: string, kind: KindFilter): [string, ExtensionKind | null] {
  return [query.trim(), kind === "all" ? null : kind];
}

/** Un texte ou une sorte restreint la liste (un catalogue vide ne se dit pas pareil). */
export function isFiltered(query: string, kind: KindFilter): boolean {
  return query.trim() !== "" || kind !== "all";
}

/** Ce que propose le bouton d'une extension du catalogue. */
export type ListingAction =
  | { type: "install" }
  | { type: "update"; version: string }
  | { type: "installed" }
  | { type: "incompatible"; requires: string | null };

type ActionInput = Pick<Listing, "version" | "installed" | "supported" | "requires">;

export function listingAction(item: ActionInput): ListingAction {
  const installed = item.installed ?? null;
  // Déjà là, ou le catalogue n'a rien de plus récent (copie de développeur, par exemple).
  if (installed && !isNewer(item.version, installed)) return { type: "installed" };
  if (!item.supported) {
    // Une version plus récente que cette Bobine ne charge pas : on garde celle qui marche.
    return installed
      ? { type: "installed" }
      : { type: "incompatible", requires: item.requires ?? null };
  }
  return installed ? { type: "update", version: item.version } : { type: "install" };
}

/** `a` est plus récente que `b` (majeur.mineur.correctif ; une étiquette `-beta` compte pour moins). */
export function isNewer(a: string, b: string): boolean {
  const pa = parts(a);
  const pb = parts(b);
  for (let i = 0; i < 3; i++) {
    const x = pa.numbers[i] ?? 0;
    const y = pb.numbers[i] ?? 0;
    if (x !== y) return x > y;
  }
  return !pa.pre && pb.pre;
}

function parts(version: string): { numbers: number[]; pre: boolean } {
  const [core = "", pre] = version.trim().replace(/^v/, "").split("-", 2);
  return {
    numbers: core.split(".").map((n) => Number.parseInt(n, 10) || 0),
    pre: pre !== undefined,
  };
}

/** Version minimale lisible d'une plage simple (`>=0.6.0` → `0.6.0`), sinon `null`. */
export function minimumVersion(range: string): string | null {
  const match = /^\s*>=\s*v?(\d+(?:\.\d+){0,2})\s*$/.exec(range);
  return match?.[1] ?? null;
}

/** Extension publiée par Genez : son id est dans l'espace `genez.` (réservé par la marketplace). */
export function isHouse(id: string): boolean {
  return id.startsWith("genez.");
}

/** Initiale d'un nom pour la vignette sans icône (première lettre ou chiffre, en capitale). */
export function monogram(name: string): string {
  const letter = /[\p{L}\p{N}]/u.exec(name)?.[0];
  return letter ? letter.toLocaleUpperCase() : "·";
}
