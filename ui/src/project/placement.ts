import type {
  Clip,
  Command_Deserialize,
  EditMode,
  Flicks,
  MediaAsset,
  Project,
  Sequence,
  Track,
  TrackId,
  TrackKind,
} from "../bindings";
import { activeSequence } from "./useProject";

/**
 * Mode de placement de l'UI : jamais d'écrasement (choix de l'utilisateur, l'écrasement
 * induit en erreur). Place libre → le clip s'y pose ; place prise → insertion, la suite
 * recule. Rien n'est jamais effacé. (`overwrite` reste dans le core pour l'IA et les scripts.)
 */
export function safeMode(
  project: Project,
  mediaId: string,
  at: Flicks,
  preferredTrack?: TrackId,
  /** Plage du média à poser (points I/O du dérush) ; absente = le média entier. */
  range?: MediaSpan,
): EditMode {
  const sequence = activeSequence(project);
  const asset = project.media.find((m) => m.id === mediaId);
  if (!sequence || !asset?.info) return "free";
  const kind: TrackKind = asset.info.kind === "audio" ? "audio" : "video";
  const track = targetTrack(sequence, kind, preferredTrack);
  if (!track) return "free";
  const length = range ? range.end - range.start : mediaDuration(project, asset);
  return rangeIsFree(track, at, at + length) ? "free" : "insert";
}

/** Une plage d'un média, en temps du média (points I/O, favori). */
export type MediaSpan = { start: Flicks; end: Flicks };

/** Piste où poser un média : la piste préférée si elle convient, sinon la première libre de verrou. */
function targetTrack(
  sequence: Sequence,
  kind: TrackKind,
  preferredTrack?: TrackId,
): Track | undefined {
  const usable = (t: Track) => t.kind === kind && !t.locked;
  return (
    sequence.tracks.find((t) => t.id === preferredTrack && usable(t)) ??
    sequence.tracks.find(usable)
  );
}

/**
 * Commandes pour poser un média sur la timeline (glisser-déposer, `,`, double-clic). Fonction PURE : elle prépare une transaction, `dispatch` la
 * valide. Les pistes manquantes (une piste audio par flux audio de la source) sont créées
 * dans la même transaction : une seule étape d'annulation.
 */
export function placeMediaCommands(
  project: Project,
  mediaId: string,
  at: Flicks,
  mode: EditMode,
  newId: () => string,
  preferredTrack?: TrackId,
  /** Plage du média (dérush, V1) ; absente = le média entier. */
  range?: MediaSpan,
): Command_Deserialize[] {
  const sequence = activeSequence(project);
  const asset = project.media.find((m) => m.id === mediaId);
  const info = asset?.info;
  if (!sequence || !info) return [];

  const kind: TrackKind = info.kind === "audio" ? "audio" : "video";
  const duration = range ? range.end - range.start : mediaDuration(project, asset);
  const end = at + duration;
  const out: Command_Deserialize[] = [];

  let target = targetTrack(sequence, kind, preferredTrack)?.id;
  if (!target) {
    target = newId();
    out.push({ type: "AddTrack", id: target, kind, index: null, name: null });
  }

  // Pistes audio pour le son d'une vidéo : libres sur la plage (placement libre), ou
  // simplement non verrouillées (insertion et écrasement libèrent la place).
  const audioStreams = info.kind === "video" ? info.audio_streams : 0;
  if (audioStreams > 0) {
    const candidates = sequence.tracks.filter(
      (t) => t.kind === "audio" && !t.locked && (mode !== "free" || rangeIsFree(t, at, end)),
    );
    for (let i = candidates.length; i < audioStreams; i++) {
      out.push({ type: "AddTrack", id: newId(), kind: "audio", index: null, name: null });
    }
  }

  out.push({
    type: "AddClip",
    id: newId(),
    media: mediaId,
    track: target,
    at,
    source_in: range ? range.start : null,
    duration: range ? duration : null,
    mode,
  });
  return out;
}

/** Durée qu'aura le clip : le média entier, ou la durée par défaut d'une image fixe. */
export function mediaDuration(project: Project, asset: MediaAsset | undefined): Flicks {
  if (!asset?.info) return 0;
  return asset.info.kind === "image" ? project.settings.still_image_duration : asset.info.duration;
}

export function rangeIsFree(track: Track, start: Flicks, end: Flicks): boolean {
  return track.clips.every(
    (c) => c.timeline_start + c.duration <= start || c.timeline_start >= end,
  );
}

/** Fin de la séquence (fin du dernier clip). */
export function sequenceEnd(sequence: Sequence): Flicks {
  let end = 0;
  for (const track of sequence.tracks) {
    for (const clip of track.clips) end = Math.max(end, clip.timeline_start + clip.duration);
  }
  return end;
}

export function allClips(sequence: Sequence | null): Clip[] {
  return sequence ? sequence.tracks.flatMap((t) => t.clips) : [];
}

/**
 * Clips qu'on peut sélectionner et modifier : ceux des pistes NON verrouillées. Une transaction
 * qui touche une piste verrouillée est refusée en entier (`locked_tracks_unchanged`).
 */
export function selectableClips(sequence: Sequence | null): Clip[] {
  return sequence ? sequence.tracks.filter((t) => !t.locked).flatMap((t) => t.clips) : [];
}

/** Les ids donnés, sans ceux des pistes verrouillées. */
export function editableIds(sequence: Sequence, ids: readonly string[]): string[] {
  const ok = new Set(selectableClips(sequence).map((c) => c.id));
  return ids.filter((id) => ok.has(id));
}

/** Le clip et ses clips liés (même `link`). */
export function linkGroup(sequence: Sequence, clipId: string): string[] {
  const clips = allClips(sequence);
  const clip = clips.find((c) => c.id === clipId);
  if (!clip?.link) return clip ? [clip.id] : [];
  return clips.filter((c) => c.link === clip.link).map((c) => c.id);
}

/**
 * Un représentant par groupe lié : les commandes (`MoveClip`, `TrimClip`…) agissent déjà sur
 * tout le groupe, il ne faut pas envoyer deux fois le même déplacement.
 */
export function onePerLinkGroup(sequence: Sequence, clipIds: string[]): string[] {
  const clips = allClips(sequence);
  const seen = new Set<string>();
  const result: string[] = [];
  // Un groupe (0.6-G) emmène ses enfants : un enfant d'un groupe aussi déplacé est sauté.
  const listed = new Set(clipIds);
  const insideListedGroup = (clip: (typeof clips)[number]) => {
    let parent = clip.props.parent ?? null;
    for (let depth = 0; parent && depth < 16; depth++) {
      const found = clips.find((c) => c.id === parent);
      if (found?.source.type !== "group") return false;
      if (listed.has(found.id)) return true;
      parent = found.props.parent ?? null;
    }
    return false;
  };
  for (const id of clipIds) {
    const clip = clips.find((c) => c.id === id);
    if (!clip) continue;
    if (insideListedGroup(clip)) continue;
    const group = clip.link ?? clip.id;
    if (seen.has(group)) continue;
    seen.add(group);
    result.push(id);
  }
  return result;
}

/**
 * Pose plusieurs médias bout à bout sur la piste `track` en insérant (la suite recule) ou en
 * écrasant (audit du 2026-11-24, P1-1 : Ctrl/Cmd ou Alt pendant le dépôt). Le son des vidéos
 * suit sur les pistes audio (le core libère la place). Les pistes audio manquantes ne sont
 * créées qu'une fois. Fonction PURE : une transaction, une étape d'annulation.
 */
export function placeMediaEdit(
  project: Project,
  mediaIds: string[],
  at: Flicks,
  mode: "insert" | "overwrite",
  newId: () => string,
  track: TrackId,
): { commands: Command_Deserialize[]; items: PlacedItem[] } {
  const commands: Command_Deserialize[] = [];
  const items: PlacedItem[] = [];
  let cursor = at;
  let tracksAdded = false;
  for (const id of mediaIds) {
    const asset = project.media.find((m) => m.id === id);
    if (!asset?.info) continue;
    const kind: TrackKind = asset.info.kind === "audio" ? "audio" : "video";
    const duration = mediaDuration(project, asset);
    const placed = placeMediaCommands(project, id, cursor, mode, newId, track).filter(
      (c) => c.type !== "AddTrack" || !tracksAdded,
    );
    tracksAdded ||= placed.some((c) => c.type === "AddTrack");
    commands.push(...placed);
    items.push({ media: id, kind, start: cursor, duration });
    cursor += duration;
  }
  return { commands, items };
}

/** Un média posé par `placeMediaBatch` : sa piste (genre) et sa plage sur la timeline. */
export type PlacedItem = { media: string; kind: TrackKind; start: Flicks; duration: Flicks };

export type BatchPlacement = {
  commands: Command_Deserialize[];
  items: PlacedItem[];
  /** Piste vidéo visée (existante ou créée), pour l'aperçu du dépôt. */
  videoTrack: TrackId | null;
  /** Une piste a été créée parce que la place était prise. */
  newTrack: boolean;
};

/**
 * Pose plusieurs médias bout à bout à partir de `at` (glisser depuis le panneau Médias, fichiers
 * déposés depuis l'OS). Jamais destructif : si la plage est prise sur la piste visée, une
 * nouvelle piste est créée pour le lot, et assez de pistes audio pour leur son. Rien ne recule
 * ni n'est effacé. Fonction PURE : une seule transaction, une seule étape d'annulation.
 */
export function placeMediaBatch(
  project: Project,
  mediaIds: string[],
  at: Flicks,
  newId: () => string,
  preferredTrack?: TrackId,
): BatchPlacement {
  const empty: BatchPlacement = { commands: [], items: [], videoTrack: null, newTrack: false };
  const sequence = activeSequence(project);
  if (!sequence) return empty;

  const items: (PlacedItem & { streams: number })[] = [];
  let cursor = at;
  for (const id of mediaIds) {
    const asset = project.media.find((m) => m.id === id);
    if (!asset?.info) continue;
    const duration = mediaDuration(project, asset);
    const kind: TrackKind = asset.info.kind === "audio" ? "audio" : "video";
    const streams = asset.info.kind === "video" ? asset.info.audio_streams : 0;
    items.push({ media: id, kind, start: cursor, duration, streams });
    cursor += duration;
  }
  if (items.length === 0) return empty;

  const out: Command_Deserialize[] = [];
  let newTrack = false;
  const freeFor = (track: Track, list: PlacedItem[]) =>
    list.every((i) => rangeIsFree(track, i.start, i.start + i.duration));
  /** Piste du genre `kind` libre pour tous les éléments, sinon une piste créée. */
  const trackFor = (kind: TrackKind, list: PlacedItem[]): TrackId | null => {
    if (list.length === 0) return null;
    const preferred = targetTrack(sequence, kind, preferredTrack);
    if (preferred && freeFor(preferred, list)) return preferred.id;
    const other = sequence.tracks.find((t) => t.kind === kind && !t.locked && freeFor(t, list));
    // Sans piste préférée du bon genre, une autre piste libre convient ; sinon on en crée une.
    if (other && preferred?.id !== preferredTrack) return other.id;
    const id = newId();
    // Une piste vidéo neuve va AU-DESSUS de celle visée (sinon de toutes) : le plan de coupe
    // déposé sur un clip passe devant lui dans le viewer (audit timeline-7). L'audio va en bas.
    const above = sequence.tracks.findIndex((t) =>
      preferred?.kind === "video" ? t.id === preferred.id : t.kind === "video",
    );
    const index = kind === "video" && above >= 0 ? above : null;
    out.push({ type: "AddTrack", id, kind, index, name: null });
    newTrack = true;
    return id;
  };

  const videoItems = items.filter((i) => i.kind === "video");
  const audioItems = items.filter((i) => i.kind === "audio");
  const videoTrack = trackFor("video", videoItems);
  const audioTrack = trackFor("audio", audioItems);

  // Son des vidéos : le core le pose sur les premières pistes audio libres de sa plage. On
  // s'assure qu'il y en a assez (les pistes créées ci-dessus sont vides, donc libres).
  const created = out.filter((c) => c.type === "AddTrack" && c.kind === "audio").length;
  let missing = 0;
  for (const item of videoItems) {
    if (item.streams === 0) continue;
    const free = sequence.tracks.filter(
      (t) =>
        t.kind === "audio" && !t.locked && rangeIsFree(t, item.start, item.start + item.duration),
    ).length;
    missing = Math.max(missing, item.streams - free - created);
  }
  for (let i = 0; i < missing; i++) {
    out.push({ type: "AddTrack", id: newId(), kind: "audio", index: null, name: null });
    newTrack = true;
  }

  for (const item of items) {
    const track = item.kind === "audio" ? audioTrack : videoTrack;
    if (!track) continue;
    out.push({
      type: "AddClip",
      id: newId(),
      media: item.media,
      track,
      at: item.start,
      source_in: null,
      duration: null,
      mode: "free",
    });
  }
  return {
    commands: out,
    items: items.map(({ streams: _, ...item }) => item),
    videoTrack,
    newTrack,
  };
}
