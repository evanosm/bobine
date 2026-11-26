import type { ContextRef, Flicks, Project, PropPath } from "../../bindings";
import { tk } from "../../i18n";
import { createStore } from "../../lib/store";
import { mediaOf } from "../../project/clipSource";
import { propKey, propLabel } from "../../project/props";
import { activeSequence } from "../../project/useProject";
import type { Selection } from "../../state/selection";
import { flicksToSeconds } from "../../time";

/**
 * Puces de contexte de l'agent (V2, knowledge/12 « Sélection façon inspecteur des DevTools ») :
 * les éléments pointés par l'utilisateur, envoyés à l'agent comme références TYPÉES
 * (`ContextRef`, défini côté Rust). Une puce peut porter plusieurs références (« 3 clips
 * sélectionnés »). Fonctions pures testées dans `context.test.ts`.
 */
export type Chip = {
  /** Clé stable (dédoublonnage, `key` React). */
  key: string;
  refs: ContextRef[];
  label: string;
};

/** Clé stable d'une référence, quel que soit l'ordre des champs. */
export function refKey(ref: ContextRef): string {
  switch (ref.kind) {
    case "clip":
    case "layer":
      return `${ref.kind}:${ref.clip}`;
    case "track":
      return `track:${ref.track}`;
    case "keyframe":
      return `keyframe:${ref.clip}:${propKey(ref.prop)}:${ref.time}`;
    case "marker":
      return `marker:${ref.marker}`;
    case "range":
      return `range:${ref.start}:${ref.end}`;
    case "property":
      return `property:${ref.clip}:${propKey(ref.prop)}`;
    case "media":
      return `media:${ref.media}`;
    case "transition":
      return `transition:${ref.transition}`;
  }
}

/** Temps court lisible : `0:12`, `1:04:05`. */
export function shortTime(seconds: number): string {
  const total = Math.max(0, Math.round(seconds));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

const span = (start: Flicks, end: Flicks) =>
  `${shortTime(flicksToSeconds(start))} → ${shortTime(flicksToSeconds(end))}`;

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

/**
 * Étiquette d'une référence, comme au survol en mode sélection :
 * « Clip · interview.mp4 · 0:12 → 1:04 ». Élément disparu : son type et son id.
 */
export function describeRef(ref: ContextRef, project: Project | null): string {
  const sequence = activeSequence(project);
  const clips = sequence?.tracks.flatMap((t) => t.clips) ?? [];
  const media = new Map(project?.media.map((m) => [m.id, m]) ?? []);
  const kind = tk(`agentContext.kinds.${ref.kind}`);
  const clipName = (id: string) => {
    const clip = clips.find((c) => c.id === id);
    const mediaId = clip ? mediaOf(clip) : null;
    const asset = mediaId ? media.get(mediaId) : undefined;
    return asset ? fileName(asset.path) : id;
  };
  const prop = (p: PropPath) =>
    propLabel(
      p,
      clips.find((c) => c.id === (ref as { clip?: string }).clip),
    );
  switch (ref.kind) {
    case "clip":
    case "layer": {
      const clip = clips.find((c) => c.id === ref.clip);
      if (!clip) return `${kind} · ${ref.clip}`;
      return `${kind} · ${clipName(ref.clip)} · ${span(clip.timeline_start, clip.timeline_start + clip.duration)}`;
    }
    case "track": {
      const track = sequence?.tracks.find((t) => t.id === ref.track);
      return `${kind} · ${track?.name ?? ref.track}`;
    }
    case "keyframe": {
      const clip = clips.find((c) => c.id === ref.clip);
      const at = clip ? clip.timeline_start + ref.time : ref.time;
      return `${kind} · ${prop(ref.prop)} · ${clipName(ref.clip)} · ${shortTime(flicksToSeconds(at))}`;
    }
    case "marker": {
      const marker = sequence?.markers.find((m) => m.id === ref.marker);
      if (!marker) return `${kind} · ${ref.marker}`;
      const where =
        marker.duration > 0
          ? span(marker.time, marker.time + marker.duration)
          : shortTime(flicksToSeconds(marker.time));
      return marker.label ? `${kind} · ${marker.label} · ${where}` : `${kind} · ${where}`;
    }
    case "range":
      return `${kind} · ${span(ref.start, ref.end)}`;
    case "property":
      return `${kind} · ${prop(ref.prop)} · ${clipName(ref.clip)}`;
    case "media": {
      const asset = media.get(ref.media);
      return `${kind} · ${asset ? fileName(asset.path) : ref.media}`;
    }
    // Transition (V4) : son type, entre les deux clips, et l'instant de la coupe.
    case "transition": {
      const found = sequence?.tracks
        .flatMap((t) => t.transitions ?? [])
        .find((x) => x.id === ref.transition);
      if (!found) return `${kind} · ${ref.transition}`;
      const to = clips.find((c) => c.id === found.to);
      const at = to ? ` · ${shortTime(flicksToSeconds(to.timeline_start))}` : "";
      return `${kind} · ${tk(`transitions.kinds.${found.kind}`)} · ${clipName(found.from)} → ${clipName(found.to)}${at}`;
    }
  }
}

export function chipOf(ref: ContextRef, project: Project | null): Chip {
  return { key: refKey(ref), refs: [ref], label: describeRef(ref, project) };
}

/** Puces ajoutées par l'utilisateur (mode sélection, `@`, clic droit). */
export const chipsStore = createStore<Chip[]>([]);

export function addChip(chip: Chip): void {
  chipsStore.set((chips) => (chips.some((c) => c.key === chip.key) ? chips : [...chips, chip]));
}

export function removeChip(key: string): void {
  chipsStore.set((chips) => chips.filter((c) => c.key !== key));
}

export function clearChips(): void {
  chipsStore.set([]);
}

/**
 * La sélection courante proposée d'office en puce (« 3 clips sélectionnés »). Les clips liés
 * (vidéo + son) comptent pour un seul élément : on garde le premier de chaque lien.
 */
export function selectionChip(selection: Selection, project: Project | null): Chip | null {
  const sequence = activeSequence(project);
  if (selection.clips.length > 0 && sequence) {
    const all = sequence.tracks.flatMap((t) => t.clips);
    const seenLinks = new Set<string>();
    const ids = selection.clips.filter((id) => {
      const link = all.find((c) => c.id === id)?.link;
      if (!link) return true;
      if (seenLinks.has(link)) return false;
      seenLinks.add(link);
      return true;
    });
    const refs: ContextRef[] = ids.map((clip) => ({ kind: "clip", clip }));
    const first = refs[0];
    const label =
      refs.length === 1 && first
        ? describeRef(first, project)
        : tk("agentContext.selectedClips", { count: refs.length });
    return { key: `selection:${ids.join(",")}`, refs, label };
  }
  if (selection.marker) return chipOf({ kind: "marker", marker: selection.marker }, project);
  if (selection.transition)
    return chipOf({ kind: "transition", transition: selection.transition }, project);
  if (selection.media.length > 0) {
    const refs: ContextRef[] = selection.media.map((media) => ({ kind: "media", media }));
    const first = refs[0];
    const label =
      refs.length === 1 && first
        ? describeRef(first, project)
        : tk("agentContext.selectedMedia", { count: refs.length });
    return { key: `selection:${selection.media.join(",")}`, refs, label };
  }
  return null;
}

/** Clé de la puce de sélection retirée d'un clic (elle revient si la sélection change). */
export const dismissedSelection = createStore<string | null>(null);

/** Références envoyées avec la demande : puces, puis la sélection si elle n'a pas été retirée. */
export function referencesToSend(chips: Chip[], selection: Chip | null): ContextRef[] {
  const all = [...chips, ...(selection ? [selection] : [])].flatMap((c) => c.refs);
  const seen = new Set<string>();
  return all.filter((ref) => {
    const key = refKey(ref);
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

/** Candidats d'une mention `@` : clips, pistes et marqueurs dont le nom contient le texte. */
export function mentionCandidates(query: string, project: Project | null, max = 8): Chip[] {
  const sequence = activeSequence(project);
  if (!sequence) return [];
  const q = query.trim().toLowerCase();
  const refs: ContextRef[] = [
    ...sequence.tracks.flatMap((t) =>
      t.clips.map((c): ContextRef => ({ kind: "clip", clip: c.id })),
    ),
    ...sequence.tracks.map((t): ContextRef => ({ kind: "track", track: t.id })),
    ...sequence.markers.map((m): ContextRef => ({ kind: "marker", marker: m.id })),
  ];
  return refs
    .map((ref) => chipOf(ref, project))
    .filter((chip) => chip.label.toLowerCase().includes(q))
    .slice(0, max);
}
