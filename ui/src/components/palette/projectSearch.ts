import type { Project } from "../../bindings";
import { openSource } from "../../project/source";
import { flicksToSeconds, formatTimecode } from "../../time";
import { openPhrase, searchPhrases } from "../search/searchIndex";
import { normalize, score } from "./categories";

/**
 * Ce que la palette ⌘K trouve en plus des actions (R-6, audit du 2026-11-24) : les médias du
 * projet et les mots des transcripts. Chaque source rend des résultats prêts à lancer ; une
 * nouvelle source (clips de la timeline, marqueurs…) s'ajoute à `RESULT_SOURCES`, sans toucher à
 * la palette.
 */
export type SearchResult = {
  /** Stable, unique : sert de clé. */
  id: string;
  kind: "media" | "transcript";
  label: string;
  /** Précision à droite : nom du fichier, minutage. */
  detail?: string;
  run: () => void;
};

/** Cinq résultats par section, comme le panneau Recherche en montre d'abord. */
export const MAX_PER_SECTION = 5;

export type ResultSource = {
  kind: SearchResult["kind"];
  /** Titre de la section (clé de traduction). */
  titleKey: string;
  /** Rapide, sur le projet déjà chargé : rendu tout de suite. */
  sync?: (project: Project | null, query: string) => SearchResult[];
  /** Plus lent (appel au moteur) : rendu après une courte pause de frappe. */
  later?: (project: Project | null, query: string) => Promise<SearchResult[]>;
};

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/** Médias dont le nom correspond, les mieux classés d'abord. */
export function mediaResults(project: Project | null, query: string): SearchResult[] {
  if (!project || !normalize(query).trim()) return [];
  return project.media
    .map((asset) => ({ asset, name: fileName(asset.path) }))
    .flatMap(({ asset, name }) => {
      const rank = score(query, name, "");
      return rank === null ? [] : [{ asset, name, rank }];
    })
    .sort((a, b) => a.rank - b.rank || a.name.localeCompare(b.name))
    .slice(0, MAX_PER_SECTION)
    .map(({ asset, name }) => ({
      id: `media:${asset.id}`,
      kind: "media" as const,
      label: name,
      run: () => openSource(asset.id),
    }));
}

async function transcriptResults(project: Project | null, query: string): Promise<SearchResult[]> {
  const hits = await searchPhrases(query);
  return hits.slice(0, MAX_PER_SECTION).map((hit, i) => {
    const asset = project?.media.find((m) => m.id === hit.media);
    const info = asset?.info;
    const fps = info?.kind === "video" ? info.fps : { num: 30, den: 1 };
    return {
      id: `transcript:${hit.media}:${hit.start}:${i}`,
      kind: "transcript" as const,
      label: hit.text,
      detail: `${asset ? fileName(asset.path) : hit.media} · ${formatTimecode(flicksToSeconds(hit.start), fps)}`,
      run: () => openPhrase(hit),
    };
  });
}

export const RESULT_SOURCES: ResultSource[] = [
  { kind: "media", titleKey: "palette.sections.media", sync: mediaResults },
  { kind: "transcript", titleKey: "palette.sections.transcripts", later: transcriptResults },
];
