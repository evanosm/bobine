import type { MediaAsset, Project } from "../../bindings";
import { naturalCompare } from "../../browser/sortFilter";
import { mediaOf } from "../../project/clipSource";
import { rangesOf } from "../../project/source";
import { baseName } from "../search/searchIndex";

/**
 * Liste du panneau Médias : tri, filtres, regroupement par dossier, sélection par plage. Fonctions
 * PURES, testées dans `mediaList.test.ts`. Rien de tout ça n'est dans le projet : ce sont des
 * réglages d'affichage (0.3 : les vrais dossiers éditables sont dans `IDEAS.md`).
 */
export type MediaSort = "added" | "name" | "date" | "duration" | "resolution" | "kind";
export const MEDIA_SORTS: readonly MediaSort[] = [
  "added",
  "name",
  "date",
  "duration",
  "resolution",
  "kind",
];

/** Sens proposé quand on choisit un tri : les plus récents, longs ou grands d'abord. */
export function defaultDescending(key: MediaSort): boolean {
  return key === "date" || key === "duration" || key === "resolution";
}

const KIND_ORDER = { video: 0, audio: 1, image: 2 } as const;

export type SortOptions = {
  /** Sens inverse de l'ordre croissant (A à Z, plus ancien, plus court, plus petit). */
  descending?: boolean;
  /** Date du fichier par id de média (ms), lue à part : le projet ne la garde pas. */
  dates?: ReadonlyMap<string, number>;
};

/** Valeur triée, `null` quand le média n'en a pas (son sans image, analyse en cours). */
function sortValue(m: MediaAsset, key: MediaSort, dates?: ReadonlyMap<string, number>) {
  const info = m.info;
  switch (key) {
    case "date":
      return dates?.get(m.id) ?? null;
    case "duration":
      return info && info.kind !== "image" ? info.duration : null;
    case "resolution":
      return info && info.kind !== "audio" ? info.width * info.height : null;
    case "kind":
      return info ? KIND_ORDER[info.kind] : null;
    default:
      return null;
  }
}

/**
 * Trie une copie de la liste. Chaque tri est stable : à valeur égale, le nom dans l'ordre naturel,
 * puis l'ordre d'import. Un média sans valeur (son pour la résolution…) reste à la fin.
 */
export function sortMedia(
  items: readonly MediaAsset[],
  key: MediaSort,
  options: SortOptions = {},
): MediaAsset[] {
  const descending = options.descending ?? defaultDescending(key);
  const sign = descending ? -1 : 1;
  const index = new Map(items.map((m, i) => [m.id, i]));
  const byImport = (a: MediaAsset, b: MediaAsset) =>
    (index.get(a.id) ?? 0) - (index.get(b.id) ?? 0);
  const byName = (a: MediaAsset, b: MediaAsset) =>
    naturalCompare(baseName(a.path), baseName(b.path)) || byImport(a, b);
  return [...items].sort((a, b) => {
    if (key === "added") return sign * byImport(a, b);
    if (key === "name") return sign * byName(a, b);
    const va = sortValue(a, key, options.dates);
    const vb = sortValue(b, key, options.dates);
    if (va === null || vb === null) {
      if (va !== vb) return va === null ? 1 : -1;
      return byName(a, b);
    }
    return sign * (va - vb) || byName(a, b);
  });
}

// --- Filtres -------------------------------------------------------------------------------

export type KindFilter = "all" | "video" | "audio" | "image";
export type Orientation = "landscape" | "portrait" | "square";

export type MediaFilters = {
  kind: KindFilter;
  /** `null` : toutes les orientations. */
  orientation: Orientation | null;
  /** Seulement les médias qui ne sont posés dans aucune séquence. */
  unused: boolean;
  favorites: boolean;
  /** Médias qui ont des moments « à voir » (dérush). */
  maybe: boolean;
  hideRejected: boolean;
};

export const NO_FILTERS: MediaFilters = {
  kind: "all",
  orientation: null,
  unused: false,
  favorites: false,
  maybe: false,
  hideRejected: false,
};

export function hasFilters(f: MediaFilters): boolean {
  return (
    f.kind !== "all" ||
    f.orientation !== null ||
    f.unused ||
    f.favorites ||
    f.maybe ||
    f.hideRejected
  );
}

/** Orientation de l'image (2 % d'écart compte encore pour carré) ; `null` pour un son. */
export function orientationOf(asset: MediaAsset): Orientation | null {
  const info = asset.info;
  if (!info || info.kind === "audio" || info.width <= 0 || info.height <= 0) return null;
  const { width, height } = info;
  if (Math.abs(width - height) <= 0.02 * Math.max(width, height)) return "square";
  return width > height ? "landscape" : "portrait";
}

/** Médias posés dans au moins une séquence du projet (compositions imbriquées comprises). */
const NO_MEDIA: MediaAsset[] = [];

/** Sélecteur stable des médias du projet (même tableau tant qu'aucun média ne change). */
export function mediaOfProject(project: Pick<Project, "media"> | null): MediaAsset[] {
  return project?.media ?? NO_MEDIA;
}

/** Ids des médias posés sur la timeline, triés, en un texte : un sélecteur qui ne change que si
 * cette liste change (déplacer un clip ne la change pas). */
export function usedMediaKey(project: Pick<Project, "sequences"> | null): string {
  return [...usedMediaIds(project)].sort().join("\n");
}

export function usedMediaIds(project: Pick<Project, "sequences"> | null): Set<string> {
  const used = new Set<string>();
  for (const sequence of project?.sequences ?? []) {
    for (const track of sequence.tracks) {
      for (const clip of track.clips) {
        const media = mediaOf(clip);
        if (media) used.add(media);
      }
    }
  }
  return used;
}

/** Les filtres se cumulent (ET). */
export function filterMedia(
  items: readonly MediaAsset[],
  filters: MediaFilters,
  used: ReadonlySet<string>,
): MediaAsset[] {
  return items.filter((m) => {
    if (filters.kind !== "all" && m.info?.kind !== filters.kind) return false;
    if (filters.orientation && orientationOf(m) !== filters.orientation) return false;
    if (filters.unused && used.has(m.id)) return false;
    if (filters.favorites && !rangesOf(m).some((r) => r.kind === "favorite")) return false;
    if (filters.maybe && !rangesOf(m).some((r) => r.kind === "maybe")) return false;
    if (filters.hideRejected && fullyRejected(m)) return false;
    return true;
  });
}

// --- Dossiers ------------------------------------------------------------------------------

export type MediaGroup = {
  /** Chemin du dossier (clé stable de l'état replié). */
  key: string;
  /** Nom affiché : relatif à la racine commune de son import, sinon le nom du dossier. */
  label: string;
  items: MediaAsset[];
};

/** Segments du dossier d'un fichier, quel que soit le séparateur (macOS, Windows). */
function folderSegments(path: string): string[] {
  const parts = path.split(/[\\/]/);
  parts.pop();
  return parts;
}

function commonPrefix(a: readonly string[], b: readonly string[]): string[] {
  let n = 0;
  while (n < a.length && n < b.length && a[n] === b[n]) n++;
  return a.slice(0, n);
}

/** Dossier de chaque média → racine de son import (même forme de segments). */
function importRoots(all: readonly MediaAsset[]): Map<string, string[]> {
  // Les médias d'un même import se suivent dans l'ordre du projet. Un dossier rejoint le lot en
  // cours si sa racine commune avec lui ne remonte pas plus haut que le parent du premier
  // dossier du lot (dossier et sous-dossiers d'un import, ou dossiers frères déposés ensemble).
  const roots = new Map<string, string[]>();
  const batches: { first: number; root: string[]; folders: string[] }[] = [];
  let current: (typeof batches)[number] | null = null;
  for (const asset of all) {
    const folder = folderSegments(asset.path);
    const key = folder.join("/");
    if (current) {
      const shared = commonPrefix(current.root, folder);
      if (shared.length >= Math.max(1, current.first - 1)) {
        current.root = shared;
        if (!current.folders.includes(key)) current.folders.push(key);
        continue;
      }
    }
    current = { first: folder.length, root: folder, folders: [key] };
    batches.push(current);
  }
  for (const batch of batches) {
    for (const folder of batch.folders) if (!roots.has(folder)) roots.set(folder, batch.root);
  }
  return roots;
}

/**
 * Range les médias (déjà triés et filtrés) sous l'en-tête de leur dossier d'origine. `all` est
 * la liste du projet dans l'ordre d'import : elle dit quels dossiers ont été importés ensemble.
 * Ordre du Finder : la racine d'un import d'abord, puis ses sous-dossiers dossier par dossier,
 * dans l'ordre naturel ; les imports entre eux par le nom de leur racine. Dans un groupe,
 * l'ordre de `items` est gardé.
 */
export function groupByFolder(
  items: readonly MediaAsset[],
  all: readonly MediaAsset[],
): MediaGroup[] {
  const roots = importRoots(all);
  const groups = new Map<string, MediaGroup & { root: string[]; relative: string[] }>();
  for (const asset of items) {
    const folder = folderSegments(asset.path);
    const key = folder.join("/");
    let group = groups.get(key);
    if (!group) {
      const root = roots.get(key) ?? folder;
      const relative = folder.slice(root.length).filter(Boolean);
      const label =
        relative.length > 0 ? relative.join(" / ") : (folder[folder.length - 1] ?? "") || "/";
      group = { key, label, items: [], root, relative };
      groups.set(key, group);
    }
    group.items.push(asset);
  }
  return [...groups.values()]
    .sort(
      (a, b) =>
        naturalCompare(a.root[a.root.length - 1] ?? "", b.root[b.root.length - 1] ?? "") ||
        naturalCompare(a.root.join("/"), b.root.join("/")) ||
        compareSegments(a.relative, b.relative),
    )
    .map(({ key, label, items }) => ({ key, label, items }));
}

/** Chemins comparés dossier par dossier : un parent avant ses enfants (« Sons » avant « Sons / Ambiances »). */
function compareSegments(a: readonly string[], b: readonly string[]): number {
  for (let i = 0; i < Math.min(a.length, b.length); i++) {
    const order = naturalCompare(a[i] ?? "", b[i] ?? "");
    if (order !== 0) return order;
  }
  return a.length - b.length;
}

/** Filtres rangés dans le menu « Filtres » (le type a son propre segmenté) : leur nombre. */
export function menuFilterCount(f: MediaFilters): number {
  return [f.orientation !== null, f.unused, f.favorites, f.maybe, f.hideRejected].filter(Boolean)
    .length;
}

// --- Sélection -----------------------------------------------------------------------------

/** Maj+clic : tous les ids entre l'ancre et le média cliqué (ancre absente : lui seul). */
export function rangeIds(
  order: readonly string[],
  anchor: string | null,
  clicked: string,
): string[] {
  const to = order.indexOf(clicked);
  const from = anchor ? order.indexOf(anchor) : -1;
  if (to < 0) return [];
  if (from < 0) return [clicked];
  const [lo, hi] = from < to ? [from, to] : [to, from];
  return order.slice(lo, hi + 1);
}

/** Le média entier est rejeté (une plage rejetée couvre tout). */
export function fullyRejected(asset: MediaAsset): boolean {
  const duration = asset.info?.duration ?? 0;
  return rangesOf(asset).some((r) => r.kind === "rejected" && r.start === 0 && r.end >= duration);
}
