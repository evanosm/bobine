import type { AutoLayout, Clip, Command_Deserialize, Sequence } from "../bindings";
import { newId } from "../lib/store";

/**
 * Groupes et autolayout (0.6-G), côté UI : lire un groupe, choisir ce qu'un clic prend dans le
 * viewer, composer les commandes. Aucune mise en page ici : elle est calculée par Rust
 * (`crates/core/src/autolayout.rs`) et arrive par `layout_boxes` (`layoutBoxes.ts`).
 */

export type GroupClip = Clip & { source: Extract<Clip["source"], { type: "group" }> };

export function isGroup(clip: Clip | undefined | null): clip is GroupClip {
  return clip?.source.type === "group";
}

export function findClip(sequence: Sequence, id: string): Clip | undefined {
  for (const track of sequence.tracks) {
    const found = track.clips.find((c) => c.id === id);
    if (found) return found;
  }
  return undefined;
}

/** Les enfants directs d'un groupe (pistes vidéo). */
export function childrenOf(sequence: Sequence, group: string): Clip[] {
  return sequence.tracks
    .filter((t) => t.kind === "video")
    .flatMap((t) => t.clips)
    .filter((c) => c.props.parent === group);
}

/** Le groupe parent d'un clip, s'il en a un. */
export function parentGroup(sequence: Sequence, clip: Clip): GroupClip | null {
  const parent = clip.props.parent ? findClip(sequence, clip.props.parent) : undefined;
  return isGroup(parent) ? parent : null;
}

/**
 * Ce qu'un clic dans le viewer prend (comme Figma) : le groupe le plus haut qui contient le clip
 * touché, sauf si la sélection est déjà DANS ce groupe (un de ses enfants est choisi) : on
 * descend alors d'un niveau, et ainsi de suite.
 */
export function pickTarget(sequence: Sequence, clip: Clip, selection: readonly string[]): string {
  const path: Clip[] = [clip];
  for (let depth = 0; depth < 16; depth++) {
    const last = path[path.length - 1];
    const group = last ? parentGroup(sequence, last) : null;
    if (!group) break;
    path.push(group);
  }
  const selected = selection
    .map((id) => findClip(sequence, id))
    .filter((c): c is Clip => c !== undefined);
  const entered = (group: Clip) =>
    selected.some((c) => c.props.parent === group.id) || selection.includes(clip.id);
  let index = path.length - 1;
  while (index > 0) {
    const level = path[index];
    if (!level || !entered(level)) break;
    index -= 1;
  }
  return path[index]?.id ?? clip.id;
}

/** Mise en page par défaut : rangée, sans écart ni marge, centrée, réserver la place. */
export function defaultLayout(): AutoLayout {
  const zero = { type: "static" as const, value: 0 };
  return {
    direction: "row",
    wrap: false,
    gap: zero,
    auto_gap: false,
    cross_gap: 0,
    padding: { top: zero, right: zero, bottom: zero, left: zero },
    align_main: "start",
    align_cross: "center",
    width: { mode: "hug", value: 0 },
    height: { mode: "hug", value: 0 },
    presence: "reserve",
    reflow: { frames: 12, easing: { type: "ease_in_out" } },
  };
}

/**
 * Les clips qu'on peut grouper dans la sélection : sur une piste vidéo, ni caméra ni calque
 * d'effets, tous avec le même parent. `null` si rien ne convient.
 */
export function groupable(sequence: Sequence, selection: readonly string[]): Clip[] | null {
  const clips = sequence.tracks
    .filter((t) => t.kind === "video")
    .flatMap((t) => t.clips)
    .filter((c) => selection.includes(c.id))
    .filter((c) => c.source.type !== "camera" && c.source.type !== "adjustment");
  if (clips.length === 0) return null;
  const parent = clips[0]?.props.parent ?? null;
  if (clips.some((c) => (c.props.parent ?? null) !== parent)) return null;
  return clips;
}

/**
 * Grouper la sélection (Maj+A avec autolayout deviné, Cmd+G sans) : une piste neuve juste SOUS
 * le plus bas des clips (le fond du groupe passe derrière eux), puis `AddGroup`, en une étape.
 */
export function groupCommands(
  sequence: Sequence,
  selection: readonly string[],
  withLayout: boolean,
  id: string = newId(),
): { commands: Command_Deserialize[]; group: string } | null {
  const clips = groupable(sequence, selection);
  if (!clips) return null;
  const lowest = Math.max(
    ...clips.map((c) => sequence.tracks.findIndex((t) => t.clips.some((k) => k.id === c.id))),
  );
  const track = newId();
  return {
    group: id,
    commands: [
      { type: "AddTrack", id: track, kind: "video", index: lowest + 1, name: null },
      {
        type: "AddGroup",
        id,
        track,
        clips: clips.map((c) => c.id),
        layout: withLayout ? defaultLayout() : null,
        guess: withLayout,
      },
    ],
  };
}

/** Dégrouper : les enfants gardent leur place à l'écran. */
export function ungroupCommands(group: string): Command_Deserialize[] {
  return [{ type: "Ungroup", group, keep_look: true }];
}

/** Libellé court d'un groupe dans la timeline : « Groupe · 3 ». */
export function groupCount(sequence: Sequence | null, group: string): number {
  return sequence ? childrenOf(sequence, group).length : 0;
}

/**
 * Enfants RANGÉS d'un groupe dans l'ordre de la mise en page, comme `groups::sorted_children`
 * (ordre, piste, début, id) ; « Hors autolayout » exclus.
 */
export function layoutOrder(sequence: Sequence, group: string): Clip[] {
  const MAX = 4_294_967_295;
  const entries = sequence.tracks.flatMap((track, index) =>
    track.kind === "video"
      ? track.clips
          .filter((c) => c.props.parent === group && !c.props.layout_item?.absolute)
          .map((clip) => ({ clip, index }))
      : [],
  );
  entries.sort(
    (a, b) =>
      (a.clip.props.layout_item?.order ?? MAX) - (b.clip.props.layout_item?.order ?? MAX) ||
      a.index - b.index ||
      a.clip.timeline_start - b.clip.timeline_start ||
      (a.clip.id < b.clip.id ? -1 : a.clip.id > b.clip.id ? 1 : 0),
  );
  return entries.map((e) => e.clip);
}

/** Vrai si `ancestor` est `clip` ou l'un de ses parents. */
export function isInside(sequence: Sequence, clip: Clip, ancestor: string): boolean {
  let current: Clip | undefined = clip;
  for (let depth = 0; current && depth < 16; depth++) {
    if (current.id === ancestor) return true;
    current = current.props.parent ? findClip(sequence, current.props.parent) : undefined;
  }
  return false;
}

/** Tous les descendants d'un groupe (enfants, puis enfants de ses groupes enfants) ; vide sinon. */
export function descendantIds(sequence: Sequence, id: string): string[] {
  const out: string[] = [];
  let level = [id];
  for (let depth = 0; depth < 9 && level.length > 0; depth++) {
    const next: string[] = [];
    for (const g of level) {
      if (!isGroup(findClip(sequence, g))) continue;
      for (const child of childrenOf(sequence, g)) {
        if (!out.includes(child.id)) {
          out.push(child.id);
          next.push(child.id);
        }
      }
    }
    level = next;
  }
  return out;
}
