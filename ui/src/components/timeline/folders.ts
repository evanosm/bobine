import type { Clip, Sequence, Track } from "../../bindings";
import { createStore, useStore } from "../../lib/store";
import { projectStore } from "../../project/useProject";

/**
 * Dossiers de groupes de la timeline (0.6.1, retour de l'utilisateur) : la piste d'un groupe et
 * les pistes de ses descendants forment un dossier, à la manière du panneau Calques de Figma,
 * REPLIÉ par défaut. Pur affichage : rien ne change dans le projet ni au rendu.
 *
 * - Une piste entre dans un dossier si TOUS ses clips descendent d'un groupe posé sur la piste
 *   tête ; une piste mixte reste visible hors du dossier. Elle va au dossier du groupe le plus
 *   proche : un groupe imbriqué fait un sous-dossier.
 * - Une piste cachée n'a ni ligne ni en-tête : aucun geste ne l'atteint (ajout, ordre, hauteur,
 *   verrou, muet gardent leur état et reviennent au dépliage).
 * - Dossiers ouverts : mémorisés par projet sur la machine (`localStorage`), jamais dans le
 *   projet. Une piste tête qui n'existe plus est simplement ignorée.
 */
export type Folders = {
  /** Piste → piste tête du dossier qui la contient. */
  owner: ReadonlyMap<string, string>;
  /** Pistes têtes de dossier (au moins une piste dedans). */
  heads: ReadonlySet<string>;
};

/** Garde-fou de la remontée des parents (le core borne la chaîne à 16). */
const MAX_DEPTH = 16;

export const NO_FOLDERS: Folders = { owner: new Map(), heads: new Set() };

/** Pistes de chaque groupe ancêtre d'un clip, du plus proche au plus lointain. */
function ancestorGroupTracks(
  clip: Clip,
  clips: ReadonlyMap<string, { clip: Clip; track: string }>,
): string[] {
  const tracks: string[] = [];
  let next = clip.props.parent ?? null;
  for (let i = 0; next && i < MAX_DEPTH; i++) {
    const parent = clips.get(next);
    if (!parent) break;
    if (parent.clip.source.type === "group") tracks.push(parent.track);
    next = parent.clip.props.parent ?? null;
  }
  return tracks;
}

export function buildFolders(sequence: Sequence | null): Folders {
  if (!sequence) return NO_FOLDERS;
  const clips = new Map<string, { clip: Clip; track: string }>();
  for (const track of sequence.tracks) {
    for (const clip of track.clips) clips.set(clip.id, { clip, track: track.id });
  }
  const owner = new Map<string, string>();
  for (const track of sequence.tracks) {
    if (track.kind !== "video" || track.clips.length === 0) continue;
    const lists = track.clips.map((c) =>
      ancestorGroupTracks(c, clips).filter((t) => t !== track.id),
    );
    // Le dossier le plus proche qui contient tous les clips de la piste. Sans cycle : chaque
    // clip d'une piste possédée descend strictement d'un clip de la piste tête.
    const head = (lists[0] ?? []).find((candidate) => lists.every((l) => l.includes(candidate)));
    if (head) owner.set(track.id, head);
  }
  return { owner, heads: new Set(owner.values()) };
}

/** Têtes de dossier qui contiennent `track`, de la plus proche à la plus lointaine. */
export function folderChain(folders: Folders, track: string): string[] {
  const chain: string[] = [];
  let next = folders.owner.get(track);
  for (let i = 0; next && i < MAX_DEPTH; i++) {
    chain.push(next);
    next = folders.owner.get(next);
  }
  return chain;
}

/** Pistes cachées : un des dossiers qui les contiennent est replié. */
export function hiddenTracks(folders: Folders, open: ReadonlySet<string>): Set<string> {
  const hidden = new Set<string>();
  for (const track of folders.owner.keys()) {
    if (folderChain(folders, track).some((head) => !open.has(head))) hidden.add(track);
  }
  return hidden;
}

/**
 * Mini-barres d'une tête de dossier replié : les clips des pistes cachées de son dossier (sous-
 * dossiers compris), une rangée par piste, dans l'ordre des pistes. `groups` : les groupes
 * ancêtres du clip (une barre n'est dessinée que dans le clip de son groupe).
 */
export type MiniBar = { clip: Clip; lane: number; groups: ReadonlySet<string> };
export type Minis = { lanes: number; bars: MiniBar[] };

export function folderMinis(sequence: Sequence, folders: Folders, head: string): Minis {
  const clips = new Map<string, Clip>();
  for (const track of sequence.tracks) for (const clip of track.clips) clips.set(clip.id, clip);
  const lanes: Track[] = sequence.tracks.filter(
    (t) => t.kind === "video" && folderChain(folders, t.id).includes(head),
  );
  const bars: MiniBar[] = [];
  lanes.forEach((track, lane) => {
    for (const clip of track.clips) {
      const groups = new Set<string>();
      let next = clip.props.parent ?? null;
      for (let i = 0; next && i < MAX_DEPTH; i++) {
        groups.add(next);
        next = clips.get(next)?.props.parent ?? null;
      }
      bars.push({ clip, lane, groups });
    }
  });
  return { lanes: lanes.length, bars };
}

/**
 * Dossiers à ouvrir pour montrer une sélection venue d'ailleurs (viewer, Bob) : ceux des clips
 * sélectionnés dont la piste est cachée. Un clip dont un groupe ancêtre est aussi sélectionné
 * (tout sélectionner, coller un groupe) est déjà représenté par ce groupe : rien à ouvrir.
 */
export function foldersToOpen(
  sequence: Sequence | null,
  folders: Folders,
  hidden: ReadonlySet<string>,
  selected: readonly string[],
): string[] {
  if (!sequence || hidden.size === 0) return [];
  const chosen = new Set(selected);
  const where = new Map<string, { clip: Clip; track: string }>();
  for (const track of sequence.tracks) {
    for (const clip of track.clips) where.set(clip.id, { clip, track: track.id });
  }
  const open = new Set<string>();
  for (const id of selected) {
    const found = where.get(id);
    if (!found || !hidden.has(found.track)) continue;
    let next = found.clip.props.parent ?? null;
    let represented = false;
    for (let i = 0; next && i < MAX_DEPTH; i++) {
      if (chosen.has(next)) represented = true;
      next = where.get(next)?.clip.props.parent ?? null;
    }
    if (represented) continue;
    for (const head of folderChain(folders, found.track)) open.add(head);
  }
  return [...open];
}

// --- Dossiers ouverts, par projet -----------------------------------------------------------

const PREFIX = "bobine.folders.";

/** Dossiers ouverts de chaque projet déjà lu (clé : id du projet). */
const openStore = createStore<Record<string, readonly string[]>>({});

/** Lus sur la machine, une fois par projet (même tableau ensuite : pas de re-rendu en boucle). */
const loaded = new Map<string, readonly string[]>();

function readOpen(project: string): readonly string[] {
  const known = openStore.get()[project] ?? loaded.get(project);
  if (known) return known;
  let saved: readonly string[] = [];
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem(PREFIX + project) ?? "[]");
    if (Array.isArray(parsed)) saved = parsed.filter((v): v is string => typeof v === "string");
  } catch {
    // Stockage indisponible ou illisible : tout replié.
  }
  loaded.set(project, saved);
  return saved;
}

/** Ouvre ou referme des dossiers (pistes têtes) du projet. */
export function setFoldersOpen(project: string, heads: readonly string[], open: boolean): void {
  const current = readOpen(project);
  const next = open
    ? [...new Set([...current, ...heads])]
    : current.filter((h) => !heads.includes(h));
  openStore.set((s) => ({ ...s, [project]: next }));
  try {
    localStorage.setItem(PREFIX + project, JSON.stringify(next));
  } catch {
    // Mémoire de confort seulement.
  }
}

export function openFolders(project: string | null): readonly string[] {
  return project ? readOpen(project) : [];
}

export function useOpenFolders(project: string | null): readonly string[] {
  const all = useStore(openStore);
  return project ? (all[project] ?? readOpen(project)) : [];
}

/**
 * Sélection faite DANS un dossier replié (clic sur une mini-barre) : elle ne doit pas l'ouvrir.
 * La timeline ignore la prochaine sélection égale à celle-ci.
 */
let quiet: string | null = null;

export function selectQuietly(ids: readonly string[]): void {
  quiet = ids.join("|");
}

/** Vrai (une seule fois) si `ids` est la sélection faite par `selectQuietly`. */
export function takeQuiet(ids: readonly string[]): boolean {
  const match = quiet !== null && quiet === ids.join("|");
  if (match) quiet = null;
  return match;
}

/** Ouvre ou referme un dossier du projet ouvert (chevron de l'en-tête, double-clic). */
export function setFolderOpen(head: string, open: boolean): void {
  const project = projectStore.get().project?.id;
  if (project) setFoldersOpen(project, [head], open);
}
