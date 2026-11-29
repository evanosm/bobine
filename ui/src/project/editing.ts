import type {
  Clip,
  Command_Deserialize,
  EditMode,
  MarkerAnchor,
  Sequence,
  Track,
} from "../bindings";
import i18n from "../i18n";
import { notify } from "../lib/notifications";
import { newId } from "../lib/store";
import { pref } from "../settings/prefs";
import {
  type ClipboardGroup,
  clipboardStore,
  type Gap,
  type Selection,
  selectClips,
  selectGap,
  selectionStore,
} from "../state/selection";
import { flicksToSeconds, secondsToFlicks, snapToFrame } from "../time";
import { run } from "./dispatch";
import { descendantIds } from "./groups";
import { pasteStart, pasteTargets } from "./pasteTracks";
import {
  allClips,
  editableIds,
  linkGroup,
  onePerLinkGroup,
  placeMediaCommands,
  rangeIsFree,
  safeMode,
  selectableClips,
  sequenceEnd,
} from "./placement";
import { playheadStore, seekTo } from "./playhead";
import { activeSequence, projectStore } from "./useProject";

/**
 * Opérations de montage classiques déclenchées par le clavier, les menus et la palette.
 * Elles ne font que PRÉPARER des commandes : `dispatch` les valide et les applique. L'UI
 * n'a aucune logique métier cachée (knowledge/04, critère « dispatch désactivé = UI inerte »).
 */

function sequence(): Sequence | null {
  return activeSequence(projectStore.get().project);
}

function playheadFlicks(seq: Sequence): number {
  return secondsToFlicks(snapToFrame(playheadStore.get().seconds, seq.fps));
}

/** Clips sous la tête de lecture, sur les pistes non verrouillées. */
export function clipsAtPlayhead(seq: Sequence): Clip[] {
  const at = playheadFlicks(seq);
  return seq.tracks
    .filter((t) => !t.locked)
    .flatMap((t) => t.clips)
    .filter((c) => c.timeline_start <= at && at < c.timeline_start + c.duration);
}

/**
 * Sélection « partielle » (Alt-clic sur la vidéo d'un clip lié, sans son audio) : les clips
 * concernés sont d'abord déliés, pour que la commande ne touche que ce qui est sélectionné.
 */
function unlinkPartialGroups(seq: Sequence, selected: string[]): Command_Deserialize[] {
  const partial = selected.filter((id) =>
    linkGroup(seq, id).some((member) => !selected.includes(member)),
  );
  return partial.length > 0 ? [{ type: "UnlinkClips", clips: partial }] : [];
}

/** Ctrl/Cmd+B : coupe à la tête de lecture les clips sélectionnés, sinon tous ceux dessous. */
export function cutAtPlayhead(): void {
  const seq = sequence();
  if (!seq) return;
  const at = playheadFlicks(seq);
  const clips = clipsToCut(seq);
  // Rien sous la tête : on le dit, au lieu d'un geste sans effet (audit timeline-14).
  if (clips.length === 0) {
    notify("info", i18n.t("history.cutNothing"));
    return;
  }
  void run(
    "history.cut",
    clips.map((clip) => ({ type: "SplitClip", clip, at, new_id: newId() })),
  );
}

/** Clips (un par groupe lié) que couperait Ctrl/Cmd+B ; vide si la tête n'est sur aucun clip visé. */
export function clipsToCut(seq: Sequence): string[] {
  const at = playheadFlicks(seq);
  const selected = selectionStore.get().clips;
  const under = clipsAtPlayhead(seq).filter(
    (c) => at > c.timeline_start && (selected.length === 0 || selected.includes(c.id)),
  );
  return onePerLinkGroup(
    seq,
    under.map((c) => c.id),
  );
}

/** Scinde un clip (et son groupe lié) à `seconds`, arrondi à l'image : « Scinder ici ». */
export function splitClipAt(clipId: string, seconds: number): void {
  const seq = sequence();
  if (!seq) return;
  const at = secondsToFlicks(snapToFrame(seconds, seq.fps));
  void run("history.cut", [{ type: "SplitClip", clip: clipId, at, new_id: newId() }]);
}

/**
 * Espace vide d'une piste à l'instant `at` (flicks), entre la fin d'un clip (ou le début de
 * la séquence) et le clip suivant. Après le dernier clip, ce n'est pas un trou : `null`.
 */
export function gapAt(track: Track, at: number): Gap | null {
  let start = 0;
  for (const clip of [...track.clips].sort((a, b) => a.timeline_start - b.timeline_start)) {
    const end = clip.timeline_start + clip.duration;
    if (at < clip.timeline_start) {
      return clip.timeline_start > start
        ? { track: track.id, start, end: clip.timeline_start }
        : null;
    }
    if (at < end) return null; // sur un clip
    start = Math.max(start, end);
  }
  return null;
}

/**
 * Ce que refermer un trou retire : la plage du trou, sur sa piste ET sur les pistes des clips
 * liés à ce qui suit (le son reste calé sur l'image). La plage se réduit à la partie vide sur
 * toutes ces pistes ; `null` s'il n'en reste rien.
 */
export function closeGapRange(
  seq: Sequence,
  gap: Gap,
): { tracks: string[]; start: number; end: number } | null {
  const track = seq.tracks.find((t) => t.id === gap.track);
  if (!track) return null;
  const tracks = new Set([track.id]);
  for (const clip of track.clips) {
    if (clip.timeline_start < gap.end) continue;
    for (const id of linkGroup(seq, clip.id)) {
      const other = seq.tracks.find((t) => t.clips.some((c) => c.id === id));
      if (other) tracks.add(other.id);
    }
  }
  let { start, end } = gap;
  for (const id of tracks) {
    for (const clip of seq.tracks.find((t) => t.id === id)?.clips ?? []) {
      const clipEnd = clip.timeline_start + clip.duration;
      if (clipEnd <= start || clip.timeline_start >= end) continue;
      // Un clip occupe une partie du trou : on garde la partie vide côté suite, sauf s'il
      // en couvre la fin (on garde alors le début).
      if (clipEnd < end) start = clipEnd;
      else end = clip.timeline_start;
    }
  }
  return end > start ? { tracks: [...tracks], start, end } : null;
}

/** Referme l'espace vide sélectionné : ce qui suit recule (comme dans un logiciel de montage classique). */
function closeGap(seq: Sequence, gap: Gap): void {
  const range = closeGapRange(seq, gap);
  if (!range) {
    notify("info", i18n.t("history.closeGapBlocked"));
    return;
  }
  void run("history.closeGap", [{ type: "RippleDeleteRange", ...range, id_prefix: newId() }]).then(
    (ok) => {
      if (ok) selectGap(null);
    },
  );
}

/** Supprimer (lift, trou laissé) ou supprimer et refermer le trou (ripple). */
export function deleteSelection(ripple: boolean): void {
  const seq = sequence();
  const selection = selectionStore.get();
  if (!seq) return;
  if (selection.gap) {
    closeGap(seq, selection.gap);
    return;
  }
  if (selection.marker) {
    void run("history.removeMarker", [{ type: "RemoveMarker", id: selection.marker }]);
    selectionStore.set((s) => ({ ...s, marker: null }));
    return;
  }
  // Une transition sélectionnée (V4) : Suppr la retire, sans toucher aux clips.
  if (selection.transition) {
    void run("history.removeTransition", [
      { type: "RemoveTransition", transitions: [selection.transition] },
    ]);
    selectionStore.set((s) => ({ ...s, transition: null }));
    return;
  }
  const clips = editableIds(seq, selection.clips);
  if (clips.length === 0) return;
  const commands = [
    ...unlinkPartialGroups(seq, clips),
    { type: "DeleteClips" as const, clips, ripple },
  ];
  void run(ripple ? "history.rippleDelete" : "history.delete", commands).then((ok) => {
    if (ok) selectClips([]);
  });
}

/** Suppr referme le trou si `editing.deleteCloses` (défaut), sinon laisse un vide. */
export function deleteCloses(): boolean {
  return pref<boolean>("editing.deleteCloses");
}

/**
 * Suppr (`alternate` faux) ou Maj+Suppr (vrai, l'inverse du réglage). Sans clip sélectionné
 * mais avec des points I et O, retire la plage sur toutes les pistes déverrouillées.
 */
export function deleteWithKey(
  alternate: boolean,
  range: { inPoint: number | null; outPoint: number | null } = { inPoint: null, outPoint: null },
): void {
  const ripple = alternate !== deleteCloses();
  const s = selectionStore.get();
  const nothingSelected = s.clips.length === 0 && !s.gap && !s.marker && !s.transition;
  if (nothingSelected && range.inPoint != null && range.outPoint != null) {
    removeRange(range.inPoint, range.outPoint, ripple);
    return;
  }
  deleteSelection(ripple);
}

/** Retire la plage [start, end] (secondes) sur les pistes déverrouillées (P1-5, plage I / O). */
export function removeRange(start: number, end: number, ripple: boolean): void {
  const seq = sequence();
  if (!seq || end <= start) return;
  const tracks = seq.tracks.filter((t) => !t.locked).map((t) => t.id);
  if (tracks.length === 0) return;
  const span = {
    tracks,
    start: secondsToFlicks(snapToFrame(start, seq.fps)),
    end: secondsToFlicks(snapToFrame(end, seq.fps)),
    id_prefix: newId(),
  };
  void run(
    ripple ? "history.rippleDelete" : "history.delete",
    ripple ? [{ type: "RippleDeleteRange", ...span }] : [{ type: "LiftRange", ...span }],
  ).then((ok) => {
    if (ok && ripple) seekTo(start);
  });
}

/** Instantané de la sélection : un groupe par clips liés, le clip sélectionné d'abord. */
function snapshotSelection(seq: Sequence): ClipboardGroup[] {
  const trackOf = (id: string) => seq.tracks.find((t) => t.clips.some((c) => c.id === id));
  return onePerLinkGroup(seq, editableIds(seq, selectionStore.get().clips)).flatMap((main) => {
    // Un groupe (0.6-G) est copié avec ses enfants, dans la même commande : le core rattache
    // les copies des enfants à la copie du groupe (`remap_parent`).
    const members = [main, ...descendantIds(seq, main)];
    const ids = [
      ...new Set(members.flatMap((m) => [m, ...linkGroup(seq, m).filter((id) => id !== m)])),
    ];
    const group = ids.flatMap((id) => {
      const track = trackOf(id);
      const clip = track?.clips.find((c) => c.id === id);
      const order = seq.tracks.findIndex((t) => t.id === track?.id);
      return track && clip ? [{ track: track.id, kind: track.kind, order, clip }] : [];
    });
    return group.length > 0 ? [group] : [];
  });
}

export function copySelection(): void {
  const seq = sequence();
  if (seq) clipboardStore.set(snapshotSelection(seq));
}

/** Couper : copier, puis supprimer en laissant le trou (comme Suppr). */
export function cutSelection(): void {
  const seq = sequence();
  if (!seq) return;
  const groups = snapshotSelection(seq);
  if (groups.length === 0) return;
  clipboardStore.set(groups);
  deleteSelection(false);
}

/**
 * Colle les clips copiés à la tête de lecture, sur leurs pistes d'origine, en gardant leurs
 * écarts. Ailleurs (autre composition, même vide), les pistes manquantes sont créées dans la même
 * transaction (`pasteTargets`). Jamais d'écrasement : si la place est prise, les copies sont
 * insérées et la suite recule.
 */
export function paste(aimed: string | null = null): void {
  const seq = sequence();
  if (!seq) return;
  const copied = clipboardStore.get();
  const { targets, commands: trackCommands } = pasteTargets(
    seq,
    copied.flatMap((group) => group.map((p) => ({ id: p.track, kind: p.kind, order: p.order }))),
    newId,
    aimed,
  );
  const groups = copied
    .map((group) =>
      group.flatMap((p) => {
        const target = targets.get(p.track);
        return target ? [{ track: target, pasted: p }] : [];
      }),
    )
    .filter((group) => group.length > 0)
    .sort(
      (a, b) => (a[0]?.pasted.clip.timeline_start ?? 0) - (b[0]?.pasted.clip.timeline_start ?? 0),
    );
  const first = groups[0]?.[0]?.pasted.clip;
  if (!first) {
    notify("info", i18n.t("history.pasteEmpty"));
    return;
  }
  const at = pasteStart(
    playheadFlicks(seq),
    groups.flatMap((group) =>
      group.map(({ track, pasted }) => ({
        track: track.track,
        offset: pasted.clip.timeline_start - first.timeline_start,
      })),
    ),
  );
  const offset = (clip: Clip) => at + (clip.timeline_start - first.timeline_start);
  const occupied = groups.some((group) =>
    group.some(({ track, pasted }) => {
      const start = offset(pasted.clip);
      // Une piste créée pour le collage est vide.
      return track.track !== null && !rangeIsFree(track.track, start, start + pasted.clip.duration);
    }),
  );
  const mode: EditMode = occupied ? "insert" : "free";
  const newIds: string[] = [];
  const pastes: Command_Deserialize[] = groups.map((group) => {
    const id = newId();
    newIds.push(id);
    return {
      type: "PasteClips",
      clips: group.map(({ track, pasted }) => ({ track: track.id, clip: pasted.clip })),
      new_id: id,
      at: offset(group[0]?.pasted.clip ?? first),
      mode,
    };
  });
  void run("history.paste", [...trackCommands, ...pastes]).then((ok) => {
    if (ok) selectClips(newIds);
  });
}

export function selectAll(): void {
  selectClips(selectableClips(sequence()).map((c) => c.id));
}

/** D : sélectionne les clips sous la tête de lecture. */
export function selectAtPlayhead(): void {
  const seq = sequence();
  if (!seq) return;
  selectClips(clipsAtPlayhead(seq).map((c) => c.id));
}

/**
 * Q / W : ripple trim du début (ou de la fin) du clip sous la tête de lecture jusqu'à elle.
 * Le reste de la séquence suit.
 */
export function rippleTrimToPlayhead(edge: "start" | "end"): void {
  const seq = sequence();
  if (!seq) return;
  const at = playheadFlicks(seq);
  const selected = selectionStore.get().clips;
  const candidates = clipsAtPlayhead(seq).filter((c) => at > c.timeline_start);
  const clip = candidates.find((c) => selected.includes(c.id)) ?? candidates[0];
  if (!clip) return;
  const delta =
    edge === "start" ? at - clip.timeline_start : at - (clip.timeline_start + clip.duration);
  void run("history.rippleTrim", [
    { type: "TrimClip", clip: clip.id, edge, delta, ripple: true },
  ]).then((ok) => {
    // Après un ripple du début, le contenu qui était sous la tête est désormais au début du clip.
    if (ok && edge === "start") seekTo(flicksToSeconds(clip.timeline_start));
  });
}

/**
 * Marqueur suivant (`1`) ou précédent (`-1`) de la tête de lecture (pur, testé). `null` s'il
 * n'y en a pas dans ce sens.
 */
export function adjacentMarker(
  seq: Sequence,
  seconds: number,
  direction: 1 | -1,
): { id: string; seconds: number } | null {
  const eps = 1e-6;
  const sorted = seq.markers
    .map((m) => ({ id: m.id, seconds: flicksToSeconds(m.time) }))
    .sort((a, b) => a.seconds - b.seconds);
  const found =
    direction > 0
      ? sorted.find((m) => m.seconds > seconds + eps)
      : [...sorted].reverse().find((m) => m.seconds < seconds - eps);
  return found ?? null;
}

/** Maj+M / Ctrl+Maj+M : va au marqueur suivant ou précédent et le sélectionne. */
export function goToMarker(direction: 1 | -1): void {
  const seq = sequence();
  if (!seq) return;
  const marker = adjacentMarker(seq, playheadStore.get().seconds, direction);
  if (!marker) {
    notify("info", i18n.t(direction > 0 ? "timeline.noNextMarker" : "timeline.noPreviousMarker"));
    return;
  }
  seekTo(marker.seconds);
  selectionStore.set((s) => ({ ...s, marker: marker.id }));
}

/**
 * E (étendre la coupe) : le bord du clip sélectionné le plus proche de la tête de lecture la
 * rejoint, sans décaler la suite. Pur : renvoie la commande, `null` si rien à faire.
 */
export function extendEditCommand(seq: Sequence, selected: readonly string[], at: number) {
  let best: { clip: string; edge: "start" | "end"; delta: number } | null = null;
  for (const clip of allClips(seq)) {
    if (!selected.includes(clip.id)) continue;
    const end = clip.timeline_start + clip.duration;
    for (const [edge, time] of [
      ["start", clip.timeline_start],
      ["end", end],
    ] as const) {
      const delta = at - time;
      // Le bord ne traverse pas le clip (au moins une image de reste, vérifiée par le core).
      if (
        delta === 0 ||
        (edge === "start" && at >= end) ||
        (edge === "end" && at <= clip.timeline_start)
      )
        continue;
      if (!best || Math.abs(delta) < Math.abs(best.delta)) best = { clip: clip.id, edge, delta };
    }
  }
  return best ? ({ type: "TrimClip", ...best, ripple: false } as const) : null;
}

export function extendEditToPlayhead(): void {
  const seq = sequence();
  if (!seq) return;
  const command = extendEditCommand(
    seq,
    editableIds(seq, selectionStore.get().clips),
    playheadFlicks(seq),
  );
  if (command) void run("history.trim", [command]);
}

/** Alt+flèches : décale la sélection d'une frame. */
export function nudgeSelection(frames: number): void {
  const seq = sequence();
  if (!seq) return;
  const clips = allClips(seq);
  const step = secondsToFlicks((seq.fps.den / seq.fps.num) * frames);
  const commands: Command_Deserialize[] = onePerLinkGroup(
    seq,
    editableIds(seq, selectionStore.get().clips),
  ).flatMap((id) => {
    const clip = clips.find((c) => c.id === id);
    if (!clip) return [];
    return [
      {
        type: "MoveClip" as const,
        clip: id,
        track: null,
        at: Math.max(0, clip.timeline_start + step),
      },
    ];
  });
  void run("history.nudge", commands);
}

export function toggleEnabled(): void {
  const seq = sequence();
  if (!seq) return;
  const selected = editableIds(seq, selectionStore.get().clips);
  const clips = allClips(seq).filter((c) => selected.includes(c.id));
  if (clips.length === 0) return;
  const enabled = !clips.every((c) => c.enabled);
  void run(enabled ? "history.enable" : "history.disable", [
    { type: "SetClipEnabled", clips: selected, enabled },
  ]);
}

export function toggleLink(): void {
  const seq = sequence();
  if (!seq) return;
  const selected = selectionStore.get().clips;
  const clips = allClips(seq).filter((c) => selected.includes(c.id));
  if (clips.some((c) => c.link)) {
    void run("history.unlink", [{ type: "UnlinkClips", clips: selected }]);
  } else if (clips.length >= 2) {
    void run("history.link", [{ type: "LinkClips", clips: selected, link: newId() }]);
  }
}

/**
 * À quel clip s'attache un marqueur posé à `at` (pur, testé), jamais à une piste : le clip
 * sélectionné (vidéo ou son ; sous la tête de lecture s'il y en a plusieurs, un par groupe lié),
 * sinon le clip sous la tête de lecture (vidéo d'abord), sinon la règle. Le core retient
 * l'instant du média d'un marqueur de clip (`source_time`).
 */
export function markerAnchorFor(
  seq: Sequence,
  selection: Pick<Selection, "clips">,
  at: number,
): MarkerAnchor {
  const clips = allClips(seq);
  const candidates = onePerLinkGroup(seq, selection.clips).flatMap((id) => {
    const clip = clips.find((c) => c.id === id);
    return clip ? [clip] : [];
  });
  const under = candidates.find(
    (c) => at >= c.timeline_start && at <= c.timeline_start + c.duration,
  );
  const tracks = [...seq.tracks].sort(
    (a, b) => Number(a.kind !== "video") - Number(b.kind !== "video"),
  );
  const atPlayhead = tracks
    .flatMap((t) => t.clips)
    .find((c) => at >= c.timeline_start && at < c.timeline_start + c.duration);
  const clip = under ?? candidates[0] ?? atPlayhead;
  return clip ? { kind: "clip", clip: clip.id, source_time: 0 } : { kind: "sequence" };
}

/** M : marqueur à la tête de lecture, sur le clip sélectionné ou sous la tête, sinon sur la règle. */
export function addMarker(label: string): void {
  const seq = sequence();
  if (!seq) return;
  const id = newId();
  const time = playheadFlicks(seq);
  const selection = selectionStore.get();
  void run("history.addMarker", [
    {
      type: "AddMarker",
      marker: {
        id,
        time,
        duration: 0,
        label,
        color: "yellow",
        author: null,
        resolved: false,
        anchor: markerAnchorFor(seq, selection, time),
      },
    },
  ]).then((ok) => {
    // La sélection du clip reste : M plusieurs fois pose plusieurs marqueurs dessus.
    if (ok) selectionStore.set((s) => ({ ...s, marker: id, gap: null }));
  });
}

/** ↑ / ↓ : point de montage précédent ou suivant. */
export function goToEditPoint(direction: -1 | 1): void {
  const seq = sequence();
  if (!seq) return;
  const now = playheadStore.get().seconds;
  const points = [
    ...new Set(allClips(seq).flatMap((c) => [c.timeline_start, c.timeline_start + c.duration])),
  ]
    .map(flicksToSeconds)
    .sort((a, b) => a - b);
  const epsilon = 1e-4;
  const target =
    direction > 0
      ? points.find((p) => p > now + epsilon)
      : [...points].reverse().find((p) => p < now - epsilon);
  if (target !== undefined) seekTo(target);
}

/**
 * `,` : médias sélectionnés dans le panneau Médias, à la tête de lecture, sur la piste cible.
 * Insérés si la place est prise (jamais d'écrasement).
 */
export function placeSelectedMedia(targetTrack: string | null): void {
  const project = projectStore.get().project;
  const seq = sequence();
  if (!project || !seq) return;
  let at = playheadFlicks(seq);
  const commands: Command_Deserialize[] = [];
  const first = selectionStore.get().media[0];
  const mode = first ? safeMode(project, first, at, targetTrack ?? undefined) : "free";
  for (const media of selectionStore.get().media) {
    const placed = placeMediaCommands(project, media, at, mode, newId, targetTrack ?? undefined);
    commands.push(...placed);
    const asset = project.media.find((m) => m.id === media);
    const info = asset?.info;
    if (info) at += info.kind === "image" ? project.settings.still_image_duration : info.duration;
  }
  void run(mode === "insert" ? "history.insert" : "history.place", commands);
}

/** Double-clic dans le panneau Médias : ajoute le média à la fin de la séquence. */
export function appendMedia(media: string): void {
  const project = projectStore.get().project;
  const seq = sequence();
  if (!project || !seq) return;
  void run("history.append", placeMediaCommands(project, media, sequenceEnd(seq), "free", newId));
}
