import type {
  Command_Deserialize,
  Flicks,
  MediaAsset,
  MediaRange,
  MediaRangeKind,
  Project,
  Rational,
} from "../bindings";
import { commands } from "../bindings";
import i18n from "../i18n";
import { reportIpcError } from "../lib/ipc";
import { notify } from "../lib/notifications";
import { createStore, newId, useStore } from "../lib/store";
import { flicksToSeconds, formatTimecode, frameToFlicks } from "../time";
import { run } from "./dispatch";
import { mediaDuration, placeMediaCommands, safeMode, sequenceEnd } from "./placement";
import { holdPosition, playheadStore, seekTo } from "./playhead";
import { activeSequence, projectStore } from "./useProject";

/**
 * Moniteur source et dérush (V1, layout Dérush). Le viewer est UNE surface wgpu (règle de
 * `04`) : il montre soit la séquence, soit un média (`commands.setSourceMonitor`). La position
 * de la séquence est gardée ici et rendue au retour.
 *
 * Les points I/O, favoris et rejets sont des DONNÉES DU PROJET (`SetMediaRange`, annulables) ;
 * seul « quel média est à l'écran » est de l'état d'affichage.
 */
export type SourceState = {
  /** Média affiché dans le viewer, `null` = la séquence. */
  media: string | null;
  /** Position de la séquence quand on est passé sur le média, rendue au retour. */
  sequenceSeconds: number;
  /** Dernier média ouvert : l'onglet « Source » du viewer le rouvre depuis la séquence. */
  lastMedia: string | null;
};

export const sourceStore = createStore<SourceState>({
  media: null,
  sequenceSeconds: 0,
  lastMedia: null,
});

export function useSource(): SourceState {
  return useStore(sourceStore);
}

/**
 * Le moniteur source vit dans tous les layouts (audit du 2026-11-24) : on n'en sort plus en
 * quittant Dérush. Il se ferme seulement si son média disparaît du projet (retiré, projet changé).
 */
let syncing = false;
export function startSourceSync(): void {
  if (syncing) return;
  syncing = true;
  projectStore.subscribe(() => {
    const { media, lastMedia } = sourceStore.get();
    const p = project();
    if (media && !assetOf(p, media)) closeSource();
    if (lastMedia && !assetOf(p, lastMedia)) sourceStore.set((s) => ({ ...s, lastMedia: null }));
  });
}

/** Ouvre un média dans le viewer (à `seconds`, temps du média). Résolue une fois le média à l'écran. */
export function openSource(media: string, seconds = 0): Promise<void> {
  const current = sourceStore.get();
  const sequenceSeconds = current.media ? current.sequenceSeconds : playheadStore.get().seconds;
  holdPosition(seconds);
  sourceStore.set({ media, sequenceSeconds, lastMedia: media });
  return commands
    .setSourceMonitor(media)
    .finally(() => seekTo(seconds))
    .catch(reportIpcError);
}

/** Retour à la séquence, à la position qu'elle avait. */
export function closeSource(): void {
  const current = sourceStore.get();
  if (!current.media) return;
  holdPosition(current.sequenceSeconds);
  sourceStore.set({
    media: null,
    sequenceSeconds: current.sequenceSeconds,
    lastMedia: current.media,
  });
  void commands
    .setSourceMonitor(null)
    .finally(() => seekTo(current.sequenceSeconds))
    .catch(reportIpcError);
}

/** Onglet « Source » du viewer depuis la séquence : rouvre le dernier média. */
export function reopenSource(): void {
  const { lastMedia } = sourceStore.get();
  if (lastMedia && assetOf(project(), lastMedia)) openSource(lastMedia, 0);
}

/**
 * Vignette survolée (panneau Médias) : `I`, `O`, `F` et `X` visent ce média à la position du
 * pointeur sur la vignette, sans l'ouvrir (comme le skimmer de Final Cut Pro).
 */
export type HoverTarget = { media: string; seconds: number };
export const hoverStore = createStore<HoverTarget | null>(null);

export function hovering(): boolean {
  return hoverStore.get() != null;
}

function project(): Project | null {
  return projectStore.get().project;
}

export function assetOf(p: Project | null, media: string | null): MediaAsset | undefined {
  return media ? p?.media.find((m) => m.id === media) : undefined;
}

export function rangesOf(asset: MediaAsset | undefined): MediaRange[] {
  return asset?.ranges ?? [];
}

/** Cadence du média (pour aligner I/O sur ses images), 30 i/s pour un son ou une image. */
export function mediaRate(asset: MediaAsset | undefined): Rational {
  const fps = asset?.info?.fps;
  return asset?.info?.kind === "video" && fps && fps.num > 0 ? fps : { num: 30, den: 1 };
}

/** Plage « marquée » (points I/O) d'un média. */
export function markedRange(asset: MediaAsset | undefined): MediaRange | undefined {
  return rangesOf(asset).find((r) => r.kind === "marked");
}

/** Instant `seconds` du média, aligné sur une de ses images et borné au média. */
function mediaTime(asset: MediaAsset, length: Flicks, seconds: number): Flicks {
  const fps = mediaRate(asset);
  const frame = Math.round((seconds * fps.num) / fps.den);
  return Math.min(Math.max(0, frameToFlicks(frame, fps)), length);
}

/**
 * Commande qui pose le point d'entrée (`in`) ou de sortie (`out`) du média à `seconds`.
 * L'autre point est gardé s'il reste cohérent, sinon il va au bord du média. PURE, testée.
 */
export function markCommand(
  p: Project,
  media: string,
  edge: "in" | "out",
  seconds: number,
  makeId: () => string = newId,
): Command_Deserialize | null {
  const asset = assetOf(p, media);
  if (!asset?.info) return null;
  const length = mediaDuration(p, asset);
  if (length <= 0) return null;
  const at = mediaTime(asset, length, seconds);
  const current = markedRange(asset);
  const one = frameToFlicks(1, mediaRate(asset));
  let start = current?.start ?? 0;
  let end = current?.end ?? length;
  if (edge === "in") {
    start = at;
    if (end <= start) end = length;
  } else {
    end = at;
    if (end <= start) start = 0;
  }
  if (end <= start) end = Math.min(length, start + one);
  if (end <= start) return null;
  return {
    type: "SetMediaRange",
    media,
    id: current?.id ?? makeId(),
    kind: "marked",
    start,
    end,
    label: null,
  };
}

/** Plage visée par F / X / `,` / `.` : les points I/O du média, sinon le média entier. */
export function targetRange(p: Project, media: string): { start: Flicks; end: Flicks } | null {
  const asset = assetOf(p, media);
  if (!asset?.info) return null;
  const marked = markedRange(asset);
  if (marked) return { start: marked.start, end: marked.end };
  const length = mediaDuration(p, asset);
  return length > 0 ? { start: 0, end: length } : null;
}

/**
 * Favori (F) ou rejet (X) sur la plage visée. Même plage déjà marquée du même type : retirée
 * (bascule). Une plage identique de l'autre type est remplacée. PURE, testée.
 */
export function toggleRangeCommands(
  p: Project,
  media: string,
  kind: Exclude<MediaRangeKind, "marked">,
  makeId: () => string = newId,
): Command_Deserialize[] {
  const range = targetRange(p, media);
  if (!range) return [];
  const same = rangesOf(assetOf(p, media)).filter(
    (r) => r.kind !== "marked" && r.start === range.start && r.end === range.end,
  );
  const existing = same.find((r) => r.kind === kind);
  if (existing) return [{ type: "RemoveMediaRange", media, id: existing.id }];
  const other = same.find((r) => r.kind !== kind);
  return [
    {
      type: "SetMediaRange",
      media,
      id: other?.id ?? makeId(),
      kind,
      start: range.start,
      end: range.end,
      label: null,
    },
  ];
}

/**
 * Étoile d'un passage trouvé (panneau Recherche) : retire le favori de ce passage exact s'il
 * existe, sinon le pose. Jamais de doublon au second clic. PURE, testée.
 */
export function toggleHitFavoriteCommands(
  p: Project | null,
  hit: { media: string; start: Flicks; end: Flicks },
  label: string,
  makeId: () => string = newId,
): Command_Deserialize[] {
  const existing = hitFavorite(p, hit);
  if (existing) return [{ type: "RemoveMediaRange", media: hit.media, id: existing.id }];
  return [
    {
      type: "SetMediaRange",
      media: hit.media,
      id: makeId(),
      kind: "favorite",
      start: hit.start,
      end: hit.end,
      label,
    },
  ];
}

/** Favori posé exactement sur ce passage, s'il y en a un. */
export function hitFavorite(
  p: Project | null,
  hit: { media: string; start: Flicks; end: Flicks },
): MediaRange | undefined {
  return rangesOf(assetOf(p, hit.media)).find(
    (r) => r.kind === "favorite" && r.start === hit.start && r.end === hit.end,
  );
}

/** Média visé par le dérush : la vignette survolée, sinon le moniteur source, sinon le premier sélectionné. */
function targetMedia(selected: string[]): string | null {
  return hoverStore.get()?.media ?? sourceStore.get().media ?? selected[0] ?? null;
}

/** Pose l'entrée ou la sortie : sur la vignette survolée (à la position du pointeur), sinon sur le média du moniteur. */
export function markSource(edge: "in" | "out"): void {
  const p = project();
  const hover = hoverStore.get();
  const media = hover?.media ?? sourceStore.get().media;
  if (!p || !media) return;
  const seconds = hover ? hover.seconds : playheadStore.get().seconds;
  const command = markCommand(p, media, edge, seconds);
  if (!command) return;
  void run(edge === "in" ? "history.markIn" : "history.markOut", [command]);
  // Retour visible, surtout quand on marque en lisant (la pastille est alors effacée).
  const fps = mediaRate(assetOf(p, media));
  notify(
    "info",
    i18n.t(edge === "in" ? "viewer.markedIn" : "viewer.markedOut", {
      time: formatTimecode(seconds, fps),
    }),
  );
}

/** Commande qui pose la plage I/O d'un passage trouvé (média, début, fin). PURE, testée. */
export function markHitCommand(
  p: Project | null,
  hit: { media: string; start: Flicks; end: Flicks },
  makeId: () => string = newId,
): Command_Deserialize | null {
  const asset = assetOf(p, hit.media);
  if (!asset || hit.end <= hit.start) return null;
  return {
    type: "SetMediaRange",
    media: hit.media,
    id: markedRange(asset)?.id ?? makeId(),
    kind: "marked",
    start: hit.start,
    end: hit.end,
    label: null,
  };
}

/**
 * Résultat de recherche : ouvre le média au début du passage et pose les points I/O dessus,
 * prêts à placer (`,` ou `.`).
 */
export function openHitWithRange(hit: { media: string; start: Flicks; end: Flicks }): void {
  const command = markHitCommand(project(), hit);
  if (command) void run("history.markHit", [command]);
  openSource(hit.media, flicksToSeconds(hit.start));
}

/** Pose un passage trouvé sur la timeline, sans ouvrir le média : à la tête de lecture ou en fin. */
export function placeHit(
  hit: { media: string; start: Flicks; end: Flicks },
  where: "playhead" | "end",
  targetTrack: string | null,
): void {
  placeMediaRange(hit.media, { start: hit.start, end: hit.end }, where, targetTrack);
}

/**
 * Commande qui déplace un bord d'une plage (`edge`) à `seconds` (temps du média), en gardant
 * au moins une image. Bord et id gardés, sinon `null`. PURE, testée.
 */
export function resizeRangeCommand(
  p: Project,
  media: string,
  range: MediaRange,
  edge: "start" | "end",
  seconds: number,
): Command_Deserialize | null {
  const asset = assetOf(p, media);
  if (!asset?.info) return null;
  const length = mediaDuration(p, asset);
  const at = mediaTime(asset, length, seconds);
  const one = frameToFlicks(1, mediaRate(asset));
  const start = edge === "start" ? Math.min(at, range.end - one) : range.start;
  const end = edge === "end" ? Math.max(at, range.start + one) : range.end;
  if (end <= start || (start === range.start && end === range.end)) return null;
  return {
    type: "SetMediaRange",
    media,
    id: range.id,
    kind: range.kind,
    start,
    end,
    label: range.label ?? null,
  };
}

/** Double-clic sur une plage : ses bords deviennent les points I/O. PURE. */
export function rangeToMarkedCommand(
  p: Project,
  media: string,
  range: MediaRange,
  makeId: () => string = newId,
): Command_Deserialize | null {
  if (range.kind === "marked") return null;
  return markHitCommand(p, { media, start: range.start, end: range.end }, makeId);
}

export function toggleRange(kind: "favorite" | "rejected", selected: string[]): void {
  const p = project();
  const media = targetMedia(selected);
  if (!p || !media) return;
  const list = toggleRangeCommands(p, media, kind);
  if (list.length === 0) return;
  const removing = list[0]?.type === "RemoveMediaRange";
  const key =
    kind === "favorite"
      ? removing
        ? "history.unfavorite"
        : "history.favorite"
      : removing
        ? "history.unreject"
        : "history.reject";
  void run(key, list);
}

/**
 * Pose la plage visée du média (I/O, sinon le média entier) sur la timeline : à la tête de
 * lecture de la SÉQUENCE (`,`, commande `media.place`) ou à la fin (`.`). Jamais d'écrasement.
 */
export function placeRange(
  where: "playhead" | "end",
  selected: string[],
  targetTrack: string | null,
): void {
  const p = project();
  const media = targetMedia(selected);
  const range = p && media ? targetRange(p, media) : null;
  if (media && range) placeMediaRange(media, range, where, targetTrack);
}

/** Pose une plage d'un média (temps du média) sur la timeline, sans jamais écraser. */
export function placeMediaRange(
  media: string,
  range: { start: Flicks; end: Flicks },
  where: "playhead" | "end",
  targetTrack: string | null,
): void {
  const p = project();
  const sequence = activeSequence(p);
  if (!p || !sequence) return;
  const source = sourceStore.get();
  const playhead = source.media ? source.sequenceSeconds : playheadStore.get().seconds;
  const fps = sequence.fps;
  const at =
    where === "end"
      ? sequenceEnd(sequence)
      : frameToFlicks(Math.round((playhead * fps.num) / fps.den), fps);
  const track = targetTrack ?? undefined;
  const mode = where === "end" ? "free" : safeMode(p, media, at, track, range);
  const list = placeMediaCommands(p, media, at, mode, newId, track, range);
  void run(mode === "insert" ? "history.insert" : "history.place", list);
}

/** Durée de ce que montre le viewer (séquence ou média), en secondes. */
export function viewerDurationSeconds(): number {
  const p = project();
  const source = sourceStore.get();
  if (source.media) return p ? flicksToSeconds(mediaDuration(p, assetOf(p, source.media))) : 0;
  const sequence = activeSequence(p);
  return sequence ? flicksToSeconds(sequenceEnd(sequence)) : 0;
}

/** Cadence de ce que montre le viewer. */
export function viewerRate(): Rational {
  const p = project();
  const source = sourceStore.get();
  if (source.media) return mediaRate(assetOf(p, source.media));
  return activeSequence(p)?.fps ?? { num: 30, den: 1 };
}
