import type {
  BrowserView_Serialize as BrowserView,
  DirEntry,
  FileInfo,
  FileKind,
  SortKey,
} from "../bindings";

/**
 * Tri et filtres du panneau Fichiers (0.3, accès rapides) : fonctions PURES, testées dans
 * `sortFilter.test.ts`. Les dossiers restent toujours en tête ; les métadonnées (durée) arrivent
 * après le listage, un fichier pas encore lu est rangé en dernier.
 */

/** Ordre naturel : « sfx 2 » avant « sfx 10 », sans tenir compte de la casse ni des accents. */
const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

export function naturalCompare(a: string, b: string): number {
  return collator.compare(a, b);
}

const KIND_ORDER: Record<FileKind, number> = { video: 0, audio: 1, image: 2, other: 3 };

function extension(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}

export type SortContext = {
  /** Métadonnées connues, par chemin. */
  infos: ReadonlyMap<string, FileInfo>;
};

/** Valeur de tri d'un fichier ; `null` = inconnue (rangée après les valeurs connues). */
function sortValue(entry: DirEntry, key: SortKey, ctx: SortContext): number | null {
  switch (key) {
    case "size":
      return entry.size;
    case "modified":
      return entry.modified_ms;
    case "added":
      return entry.added_ms;
    case "duration": {
      const info = ctx.infos.get(entry.path);
      if (!info) return null;
      return info.readable ? info.duration_ms : null;
    }
    default:
      return 0;
  }
}

/** Trie un listage selon la vue (dossiers en tête, puis le critère, puis le nom). */
export function sortEntries(
  entries: readonly DirEntry[],
  view: Pick<BrowserView, "sort" | "descending">,
  ctx: SortContext,
): DirEntry[] {
  const sign = view.descending ? -1 : 1;
  return [...entries].sort((a, b) => {
    if (a.is_dir !== b.is_dir) return a.is_dir ? -1 : 1;
    const byName = naturalCompare(a.name, b.name);
    if (a.is_dir) return view.sort === "name" ? sign * byName : byName;
    switch (view.sort) {
      case "name":
        return sign * byName;
      case "kind": {
        const byKind = KIND_ORDER[a.kind] - KIND_ORDER[b.kind];
        if (byKind !== 0) return sign * byKind;
        const byExt = naturalCompare(extension(a.name), extension(b.name));
        return byExt !== 0 ? sign * byExt : byName;
      }
      default: {
        const va = sortValue(a, view.sort, ctx);
        const vb = sortValue(b, view.sort, ctx);
        // Inconnue : toujours en dernier, quel que soit le sens.
        if (va === null || vb === null) {
          if (va === vb) return byName;
          return va === null ? 1 : -1;
        }
        return va !== vb ? sign * (va - vb) : byName;
      }
    }
  });
}

/** Retire les accents et la casse (« Été » trouve « ete »). */
export function fold(text: string): string {
  return text
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();
}

export function matchesQuery(name: string, query: string): boolean {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const target = fold(name);
  return words.every((word) => target.includes(word));
}

export type FilterContext = SortContext & {
  favorites: ReadonlySet<string>;
  labels: Readonly<Partial<Record<string, string>>>;
  query: string;
};

/** Filtres de la vue : genre, durée, favoris, étiquette, recherche (tous combinés). */
export function filterEntries(
  entries: readonly DirEntry[],
  view: Pick<BrowserView, "kinds" | "max_duration_ms" | "favorites_only" | "label">,
  ctx: FilterContext,
): DirEntry[] {
  return entries.filter((entry) => {
    if (!matchesQuery(entry.name, ctx.query)) return false;
    if (view.favorites_only && !ctx.favorites.has(entry.path)) return false;
    if (view.label != null && ctx.labels[entry.path] !== view.label) return false;
    // Les dossiers restent visibles (on y navigue) sauf filtre de marquage.
    if (entry.is_dir) return true;
    if (view.kinds.length > 0) {
      const kind = ctx.infos.get(entry.path)?.kind ?? entry.kind;
      if (!view.kinds.includes(kind)) return false;
    }
    if (view.max_duration_ms != null) {
      const info = ctx.infos.get(entry.path);
      if (!info?.readable || info.duration_ms <= 0) return false;
      if (info.duration_ms > view.max_duration_ms) return false;
    }
    return true;
  });
}

/** La vue a besoin de la durée de TOUS les fichiers (tri ou filtre de durée). */
export function needsAllInfo(view: Pick<BrowserView, "sort" | "max_duration_ms">): boolean {
  return view.sort === "duration" || view.max_duration_ms != null;
}

/** Une vue a-t-elle un filtre actif (pour l'état « aucun résultat » et la pastille). */
export function hasFilter(
  view: Pick<BrowserView, "kinds" | "max_duration_ms" | "favorites_only" | "label">,
): boolean {
  return (
    view.kinds.length > 0 || view.max_duration_ms != null || view.favorites_only || !!view.label
  );
}

/**
 * Sélection après un clic : simple (remplace), Cmd/Ctrl (ajoute ou retire), Maj (plage depuis
 * l'ancre, dans l'ordre affiché).
 */
export function selectAfterClick(
  order: readonly string[],
  selected: readonly string[],
  anchor: string | null,
  clicked: string,
  mode: "single" | "toggle" | "range",
): string[] {
  if (mode === "toggle") {
    return selected.includes(clicked)
      ? selected.filter((p) => p !== clicked)
      : [...selected, clicked];
  }
  if (mode === "range" && anchor != null) {
    const from = order.indexOf(anchor);
    const to = order.indexOf(clicked);
    if (from >= 0 && to >= 0) {
      const [lo, hi] = from < to ? [from, to] : [to, from];
      return order.slice(lo, hi + 1);
    }
  }
  return [clicked];
}

/** Élément voisin dans l'ordre affiché (flèches), borné aux extrémités. */
export function neighbour(
  order: readonly string[],
  current: string | null,
  step: number,
): string | null {
  if (order.length === 0) return null;
  const index = current == null ? -1 : order.indexOf(current);
  if (index < 0) return order[step > 0 ? 0 : order.length - 1] ?? null;
  return order[Math.min(order.length - 1, Math.max(0, index + step))] ?? null;
}

/** Vue par défaut d'un emplacement (même valeurs que `BrowserView::default` en Rust). */
export const DEFAULT_VIEW: BrowserView = {
  sort: "name",
  descending: false,
  layout: "list",
  thumb_size: 96,
  kinds: [],
  max_duration_ms: null,
  favorites_only: false,
  label: null,
  recursive: false,
};
