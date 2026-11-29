import type { Command_Deserialize, Sequence, Track, TrackKind } from "../bindings";

/** Une piste copiée : son id et son genre dans la composition d'origine, et sa place (0 = en haut). */
export type CopiedTrack = { id: string; kind: TrackKind; order: number };

/** Piste où coller : une piste existante, ou une piste créée par `commands`. */
export type PasteTarget = { id: string; track: Track | null };

/**
 * Pistes où coller des clips copiés (hotfix 2026-11-29). Dans la même composition, chaque clip
 * retrouve sa piste. Ailleurs, chaque piste copiée prend une piste libre du même genre, de haut en
 * bas dans le même ordre, et il en est créé quand il en manque (composition vide comprise) : deux
 * pistes copiées ne tombent jamais sur la même. Les vidéos créées vont sous les vidéos existantes,
 * l'audio en bas, ce qui garde l'empilement d'origine.
 */
export function pasteTargets(
  sequence: Sequence,
  copied: CopiedTrack[],
  newId: () => string,
  /** Piste visée avant de coller : la plus haute piste copiée de son genre y va, les autres dessous. */
  aimed: string | null = null,
): { targets: Map<string, PasteTarget>; commands: Command_Deserialize[] } {
  const targets = new Map<string, PasteTarget>();
  const commands: Command_Deserialize[] = [];
  const unique = [...new Map(copied.map((t) => [t.id, t])).values()].sort(
    (a, b) => a.order - b.order,
  );
  const used = new Set<string>();
  const aimedIndex = sequence.tracks.findIndex((t) => t.id === aimed && !t.locked);
  const aimedTrack = sequence.tracks[aimedIndex];
  if (aimedTrack) {
    // Piste visée : les pistes copiées de son genre la prennent, puis celles d'en dessous.
    const below = sequence.tracks
      .slice(aimedIndex)
      .filter((t) => t.kind === aimedTrack.kind && !t.locked);
    for (const source of unique.filter((s) => s.kind === aimedTrack.kind)) {
      const next = below.shift();
      if (!next) break;
      targets.set(source.id, { id: next.id, track: next });
      used.add(next.id);
    }
  }
  // Même composition : la piste d'origine, si elle existe encore et n'est pas verrouillée.
  for (const source of unique) {
    if (targets.has(source.id)) continue;
    const same = sequence.tracks.find(
      (t) => t.id === source.id && t.kind === source.kind && !t.locked && !used.has(t.id),
    );
    if (same) {
      targets.set(source.id, { id: same.id, track: same });
      used.add(same.id);
    }
  }
  // Index où insérer une vidéo neuve : sous la dernière vidéo (les pistes vidéo sont en tête).
  let videoInsert = sequence.tracks.filter((t) => t.kind === "video").length;
  for (const source of unique) {
    if (targets.has(source.id)) continue;
    const free = sequence.tracks.find(
      (t) => t.kind === source.kind && !t.locked && !used.has(t.id),
    );
    if (free) {
      targets.set(source.id, { id: free.id, track: free });
      used.add(free.id);
      continue;
    }
    const id = newId();
    const index = source.kind === "video" ? videoInsert++ : null;
    commands.push({ type: "AddTrack", id, kind: source.kind, index, name: null });
    targets.set(source.id, { id, track: null });
  }
  return { targets, commands };
}

/** Un clip à coller : sa piste (null = créée pour le collage, donc vide) et son décalage. */
export type PastePlacement = { track: Track | null; offset: number };

/**
 * Début du collage (hotfix 2026-11-29) : jamais au milieu d'un clip. Si un clip collé commencerait
 * à l'intérieur d'un clip de sa piste, tout le collage recule juste après ce clip, et on revérifie
 * (le suivant peut en chevaucher un autre). Le collage insère alors sur une limite, sans couper.
 */
export function pasteStart(at: number, placements: PastePlacement[]): number {
  let start = at;
  // Chaque tour avance d'au moins un clip : borné par le nombre de clips des pistes visées.
  const limit = placements.reduce((n, p) => n + (p.track?.clips.length ?? 0), 0);
  for (let turn = 0; turn <= limit; turn++) {
    const inside = placements.flatMap((p) => {
      const begin = start + p.offset;
      const hit = p.track?.clips.find(
        (c) => c.timeline_start < begin && begin < c.timeline_start + c.duration,
      );
      return hit ? [hit.timeline_start + hit.duration - begin] : [];
    });
    if (inside.length === 0) return start;
    start += Math.max(...inside);
  }
  return start;
}
