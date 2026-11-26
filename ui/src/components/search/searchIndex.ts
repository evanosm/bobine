import { commands, type MediaAsset, type TranscriptHit } from "../../bindings";
import { openHitWithRange, placeHit } from "../../project/source";

/**
 * Recherche réutilisable (audit du 2026-11-24) : le panneau Phrases, le panneau Médias et la
 * palette ⌘K passent par ici, pour que « trouver un média » et « trouver une phrase » se
 * comportent pareil partout.
 *
 * API :
 * - `baseName(path)` : nom de fichier affiché d'un média ;
 * - `matchMedia(assets, query, transcriptTexts?)` : médias dont le NOM, ou le transcript (texte
 *   déjà passé en minuscules, par id de média), contient la requête ; PUR, instantané ;
 * - `searchPhrases(query)` : passages parlés de TOUS les transcripts (`TranscriptHit`, avec
 *   `media`, `start`, `end`, `text` en temps du média) ; asynchrone, à appeler après une
 *   courte attente de frappe ;
 * - `openPhrase(hit)` : ouvre le média au passage dans le moniteur source avec les points I/O
 *   déjà posés dessus ;
 * - `addPhrase(hit, where, track)` : pose le passage sur la timeline (`"end"` ou `"playhead"`),
 *   sans ouvrir le média ni écraser quoi que ce soit.
 */
export function baseName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

export function matchMedia(
  assets: readonly MediaAsset[],
  query: string,
  transcriptTexts: Readonly<Record<string, string>> = {},
): MediaAsset[] {
  const q = query.trim().toLowerCase();
  if (!q) return [...assets];
  return assets.filter(
    (asset) =>
      baseName(asset.path).toLowerCase().includes(q) ||
      (transcriptTexts[asset.id] ?? "").includes(q),
  );
}

export function searchPhrases(query: string): Promise<TranscriptHit[]> {
  return commands.searchTranscripts(query.trim());
}

export function openPhrase(hit: TranscriptHit): void {
  openHitWithRange(hit);
}

export function addPhrase(
  hit: TranscriptHit,
  where: "playhead" | "end",
  targetTrack: string | null,
): void {
  placeHit(hit, where, targetTrack);
}
