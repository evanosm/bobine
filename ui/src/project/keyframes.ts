import type {
  Clip,
  Command_Deserialize,
  CopiedKeyframe,
  Easing,
  KeyframeRef,
  PropPath,
  PropValue,
  Sequence,
} from "../bindings";
import { tk } from "../i18n";
import { createStore, useStore } from "../lib/store";
import { secondsToFlicks } from "../time";
import { type AnyKey, animatedProps, keysOf } from "./animation";
import { run } from "./dispatch";
import { layoutOrder } from "./groups";
import { playheadStore } from "./playhead";
import { sameProp } from "./props";
import { activeSequence, projectStore } from "./useProject";

/**
 * Keyframes (knowledge/12, V5) : sélection, presse-papiers et commandes. La sélection et le
 * presse-papiers sont de l'état d'AFFICHAGE (jamais dans le projet) ; chaque geste part en UNE
 * transaction (`run`).
 */

export { ANIMATABLE, animatedProps, animOf, keysOf, refKey } from "./animation";

export function sameRef(a: KeyframeRef, b: KeyframeRef): boolean {
  return a.clip === b.clip && sameProp(a.prop, b.prop) && a.time === b.time;
}

function clipsOf(sequence: Sequence | null): Clip[] {
  return sequence?.tracks.flatMap((t) => t.clips) ?? [];
}

export function findClip(sequence: Sequence | null, id: string): Clip | undefined {
  return clipsOf(sequence).find((c) => c.id === id);
}

export function findKey(sequence: Sequence | null, ref: KeyframeRef): AnyKey | undefined {
  const clip = findClip(sequence, ref.clip);
  return clip ? keysOf(clip, ref.prop).find((k) => k.time === ref.time) : undefined;
}

/** Garde seulement les références qui existent encore (après une annulation, un rognage…). */
export function existingRefs(sequence: Sequence | null, refs: KeyframeRef[]): KeyframeRef[] {
  return refs.filter((r) => findKey(sequence, r) !== undefined);
}

/** Easing commun à toutes les keyframes, `null` s'il diffère (ou rien de sélectionné). */
export function commonEasing(sequence: Sequence | null, refs: KeyframeRef[]): Easing | null {
  const easings = refs.map((r) => findKey(sequence, r)?.easing).filter((e) => e !== undefined);
  const first = easings[0];
  if (!first) return null;
  const same = easings.every((e) => JSON.stringify(e) === JSON.stringify(first));
  return same ? first : null;
}

/** Toutes les keyframes d'un clip (pour « tout adoucir », la sélection d'un clip entier). */
export function allRefs(clip: Clip): KeyframeRef[] {
  return animatedProps(clip).flatMap((prop) =>
    keysOf(clip, prop).map((k) => ({ clip: clip.id, prop, time: k.time })),
  );
}

// ---------------------------------------------------------------------------------------
// Sélection et presse-papiers (affichage)
// ---------------------------------------------------------------------------------------

export const keyframeSelectionStore = createStore<KeyframeRef[]>([]);

export function useKeyframeSelection(): KeyframeRef[] {
  return useStore(keyframeSelectionStore);
}

export function selectKeyframes(refs: KeyframeRef[]): void {
  keyframeSelectionStore.set(refs);
}

/** Maj/Ctrl+clic : ajoute la keyframe, ou la retire si elle y était. */
export function toggleKeyframe(ref: KeyframeRef): void {
  keyframeSelectionStore.set((list) =>
    list.some((r) => sameRef(r, ref)) ? list.filter((r) => !sameRef(r, ref)) : [...list, ref],
  );
}

export function hasKeyframeSelection(): boolean {
  const seq = activeSequence(projectStore.get().project);
  return existingRefs(seq, keyframeSelectionStore.get()).length > 0;
}

/** Keyframes copiées : temps relatifs à la première, propriété, valeur, easing. */
export const keyframeClipboard = createStore<CopiedKeyframe[] | null>(null);
/** Easing copié (« Copier l'easing »). */
export const easingClipboard = createStore<Easing | null>(null);

/** Prépare la copie : temps relatifs à la plus ancienne keyframe (pur, testé). */
export function copyKeyframes(sequence: Sequence | null, refs: KeyframeRef[]): CopiedKeyframe[] {
  const found = refs.flatMap((ref) => {
    const key = findKey(sequence, ref);
    return key ? [{ ref, key }] : [];
  });
  const first = Math.min(...found.map((f) => f.ref.time));
  return found
    .map(({ ref, key }) => ({
      prop: ref.prop,
      offset: ref.time - first,
      value: key.value as PropValue,
      easing: key.easing,
    }))
    .sort((a, b) => a.offset - b.offset);
}

// ---------------------------------------------------------------------------------------
// Commandes (une transaction chacune)
// ---------------------------------------------------------------------------------------

function current(): { seq: Sequence | null; refs: KeyframeRef[] } {
  const seq = activeSequence(projectStore.get().project);
  return { seq, refs: existingRefs(seq, keyframeSelectionStore.get()) };
}

/** Les références après un décalage : la sélection suit les keyframes déplacées. */
function shifted(refs: KeyframeRef[], map: (ref: KeyframeRef) => number): KeyframeRef[] {
  return refs.map((r) => ({ ...r, time: map(r) }));
}

export async function setEasing(refs: KeyframeRef[], easing: Easing): Promise<void> {
  if (refs.length === 0) return;
  await run("history.keyframeEasing", [{ type: "SetKeyframeEasing", keys: refs, easing }], {
    count: refs.length,
  });
}

export function setSelectedEasing(easing: Easing): void {
  void setEasing(current().refs, easing);
}

/** Décale la sélection de `delta` flicks (glisser, `Alt+←/→`). */
export async function moveKeyframes(refs: KeyframeRef[], delta: number): Promise<void> {
  if (refs.length === 0 || delta === 0) return;
  const ok = await run("history.moveKeyframes", [{ type: "MoveKeyframes", keys: refs, delta }], {
    count: refs.length,
  });
  if (ok) selectKeyframes(shifted(refs, (r) => r.time + delta));
}

/** `Alt+←/→` : une image de la séquence. */
export function nudgeKeyframes(frames: number): void {
  const { seq, refs } = current();
  if (!seq) return;
  const frame = Math.round((705_600_000 * seq.fps.den) / seq.fps.num);
  void moveKeyframes(refs, frames * frame);
}

/**
 * Écart au pivot après un étirement par `num / den`, arrondi au flick le plus proche EXACTEMENT
 * comme `scale_keyframes` (Rust, i128) : en entiers, sinon la sélection perdait une keyframe
 * décalée d'un flick (pur, testé).
 */
export function scaledOffset(from: number, num: number, den: number): number {
  const top = BigInt(from) * BigInt(num) * 2n + BigInt(den);
  const bottom = BigInt(den) * 2n;
  // Division euclidienne (vers −∞ pour un diviseur positif), comme `div_euclid`.
  const q = top / bottom;
  return Number(top % bottom < 0n ? q - 1n : q);
}

/**
 * Étire ou resserre autour de `pivot` (flicks de la séquence) par `num / den`. Les nouveaux
 * instants (calculés comme dans `scale_keyframes`) gardent la sélection.
 */
export async function scaleKeyframes(
  refs: KeyframeRef[],
  pivot: number,
  num: number,
  den: number,
): Promise<void> {
  const { seq } = current();
  if (refs.length === 0 || num <= 0 || den <= 0 || num === den) return;
  const ok = await run(
    "history.scaleKeyframes",
    [{ type: "ScaleKeyframes", keys: refs, pivot, num, den }],
    { count: refs.length, percent: Math.round((num / den) * 100) },
  );
  if (!ok) return;
  selectKeyframes(
    shifted(refs, (r) => {
      const start = findClip(seq, r.clip)?.timeline_start ?? 0;
      return pivot + scaledOffset(start + r.time - pivot, num, den) - start;
    }),
  );
}

export async function reverseSelection(): Promise<void> {
  const { refs } = current();
  if (refs.length < 2) return;
  await run("history.reverseKeyframes", [{ type: "ReverseKeyframes", keys: refs }], {
    count: refs.length,
  });
}

export async function deleteSelectedKeyframes(): Promise<void> {
  const { refs } = current();
  if (refs.length === 0) return;
  const commands: Command_Deserialize[] = refs.map((r) => ({ type: "RemoveKeyframe", ...r }));
  await run("history.deleteKeyframes", commands, { count: refs.length });
  selectKeyframes([]);
}

export function copySelectedKeyframes(): void {
  const { seq, refs } = current();
  if (refs.length > 0) keyframeClipboard.set(copyKeyframes(seq, refs));
}

/**
 * Instant de collage (relatif au clip) : la tête de lecture, reculée si besoin pour que toutes
 * les keyframes copiées tiennent dans le clip (avant la 0.6-A, un collage près de la fin était
 * refusé par le moteur). `null` si la copie est plus longue que le clip (pur, testé).
 */
export function pasteTime(
  copied: CopiedKeyframe[],
  duration: number,
  local: number,
): number | null {
  const span = Math.max(0, ...copied.map((k) => k.offset));
  if (span > duration) return null;
  return Math.min(Math.max(0, local), duration - span);
}

/** Colle à la tête de lecture, sur le premier clip sélectionné (temps relatifs gardés). */
export async function pasteKeyframes(clipId: string): Promise<void> {
  const copied = keyframeClipboard.get();
  const seq = activeSequence(projectStore.get().project);
  const clip = findClip(seq, clipId);
  if (!copied || copied.length === 0 || !clip) return;
  const local = secondsToFlicks(playheadStore.get().seconds) - clip.timeline_start;
  // Trop longue pour le clip : le moteur refuse et dit pourquoi.
  const at = pasteTime(copied, clip.duration, local) ?? 0;
  const ok = await run(
    "history.pasteKeyframes",
    [{ type: "PasteKeyframes", clip: clip.id, at, keys: copied }],
    {
      count: copied.length,
    },
  );
  if (ok)
    selectKeyframes(copied.map((k) => ({ clip: clip.id, prop: k.prop, time: at + k.offset })));
}

export function copySelectedEasing(): void {
  const { seq, refs } = current();
  const easing = commonEasing(seq, refs) ?? (refs[0] ? findKey(seq, refs[0])?.easing : null);
  if (easing) easingClipboard.set(easing);
}

export function pasteEasing(): void {
  const easing = easingClipboard.get();
  if (easing) setSelectedEasing(easing);
}

/** « Supprimer toute l'animation » (Réinitialiser, Inspector) : garde la valeur à `at`. */
export async function clearAnimation(clip: string, prop: PropPath, at: number): Promise<void> {
  await run("history.clearAnimation", [{ type: "ClearAnimation", clip, prop, at }], {
    prop: tk(`agentSummary.props.${prop}`),
  });
  keyframeSelectionStore.set((list) =>
    list.filter((r) => !(r.clip === clip && sameProp(r.prop, prop))),
  );
}

/**
 * `[` et `]` : keyframe précédente ou suivante (toutes propriétés) des clips sélectionnés,
 * ou de tous les clips si rien n'est sélectionné. Renvoie l'instant (secondes) ou `null`.
 */
export function adjacentKeyframe(
  sequence: Sequence | null,
  clipIds: string[],
  playheadSeconds: number,
  direction: -1 | 1,
): number | null {
  const clips = clipsOf(sequence).filter((c) => clipIds.length === 0 || clipIds.includes(c.id));
  const times = clips.flatMap((clip) =>
    animatedProps(clip).flatMap((prop) =>
      keysOf(clip, prop)
        .filter((k) => k.time >= 0 && k.time <= clip.duration)
        .map((k) => (clip.timeline_start + k.time) / 705_600_000),
    ),
  );
  const epsilon = 1e-4;
  const candidates = times.filter((t) =>
    direction > 0 ? t > playheadSeconds + epsilon : t < playheadSeconds - epsilon,
  );
  if (candidates.length === 0) return null;
  return direction > 0 ? Math.min(...candidates) : Math.max(...candidates);
}

/** Keyframes cachées par un rognage : avant le début ou après la fin du clip (V5). */
export function hiddenKeyframes(clip: Clip): { before: boolean; after: boolean } {
  let before = false;
  let after = false;
  for (const prop of animatedProps(clip)) {
    for (const k of keysOf(clip, prop)) {
      if (k.time < 0) before = true;
      if (k.time > clip.duration) after = true;
    }
  }
  return { before, after };
}

/**
 * Ordre d'une cascade (0.6-A) : les clips choisis qui sont animés, du premier au dernier dans
 * le temps, puis de la piste du haut à celle du bas (pur, testé) ; un groupe rangé : ses enfants dans l'ordre de la mise en page.
 */
export function staggerOrder(sequence: Sequence | null, ids: string[]): string[] {
  // Groupe rangé choisi (0.6-G) : ses enfants animés, dans l'ordre de la mise en page.
  const groups = sequence
    ? ids
        .map((id) => findClip(sequence, id))
        .filter((c) => c?.source.type === "group" && c.source.layout)
    : [];
  if (sequence && groups.length > 0) {
    return groups.flatMap((g) =>
      layoutOrder(sequence, g?.id ?? "")
        .filter((c) => animatedProps(c).length > 0)
        .map((c) => c.id),
    );
  }
  const placed = (sequence?.tracks ?? []).flatMap((track, row) =>
    track.clips
      .filter((c) => ids.includes(c.id) && animatedProps(c).length > 0)
      .map((c) => ({ id: c.id, start: c.timeline_start, row })),
  );
  return placed.sort((a, b) => a.start - b.start || a.row - b.row).map((c) => c.id);
}

/** Pas d'une cascade en flicks : `seconds` ramené à un nombre entier d'images (une au moins). */
export function staggerStep(seconds: number, fps: { num: number; den: number }): number {
  const frame = (705_600_000 * fps.den) / fps.num;
  const frames = Math.max(1, Math.round(seconds / (frame / 705_600_000)));
  return Math.round(frames * frame);
}

/** Cascade : chaque clip animé choisi démarre un pas après le précédent (une transaction). */
export async function staggerClips(ids: string[], seconds: number): Promise<void> {
  const seq = activeSequence(projectStore.get().project);
  const clips = staggerOrder(seq, ids);
  if (!seq || clips.length < 2) return;
  const ok = await run(
    "history.staggerKeyframes",
    [{ type: "StaggerKeyframes", clips, step: staggerStep(seconds, seq.fps) }],
    { count: clips.length },
  );
  if (ok)
    keyframeSelectionStore.set((list) =>
      existingRefs(activeSequence(projectStore.get().project), list),
    );
}
