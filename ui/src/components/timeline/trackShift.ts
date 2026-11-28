import type { Sequence } from "../../bindings";
import { linkGroup, onePerLinkGroup } from "../../project/placement";
import type { Row } from "./geometry";

/**
 * Glisser vertical d'une sélection (0.6.3) : le décalage de pistes de l'ancre s'applique à
 * chaque clip sur les pistes de SON type (vidéo avec vidéo, son avec son). Le son lié suit sa
 * vidéo. Fonction PURE, testée.
 */
export type TrackShift = {
  /** Décalage retenu, en pistes du même type (0 = aucune piste ne change). */
  rows: number;
  /** Piste d'arrivée de chaque clip qui change de piste. */
  targets: Map<string, string>;
};

const NONE: TrackShift = { rows: 0, targets: new Map() };

/**
 * `rows` : pistes affichées (les pistes cachées d'un dossier replié ne bougent pas).
 * Le décalage voulu est celui qui mène l'ancre de sa piste à `targetTrack` ; il est borné pour
 * qu'aucun clip ne sorte des pistes existantes ni ne tombe sur une piste verrouillée.
 */
export function trackShift(
  seq: Sequence,
  rows: readonly Row[],
  ids: readonly string[],
  anchorTrack: string,
  targetTrack: string,
): TrackShift {
  const anchor = rows.find((r) => r.track.id === anchorTrack)?.track;
  if (!anchor) return NONE;
  const sameKind = (kind: string) => rows.filter((r) => r.track.kind === kind).map((r) => r.track);
  const from = sameKind(anchor.kind).findIndex((t) => t.id === anchorTrack);
  const to = sameKind(anchor.kind).findIndex((t) => t.id === targetTrack);
  if (from < 0 || to < 0 || from === to) return NONE;

  // Un représentant par groupe lié, puis tout son groupe : le son suit la vidéo.
  const members = new Set(onePerLinkGroup(seq, [...ids]).flatMap((id) => linkGroup(seq, id)));
  const placed = [...members].flatMap((id) => {
    const track = seq.tracks.find((t) => t.clips.some((c) => c.id === id));
    if (!track) return [];
    const list = sameKind(track.kind);
    const index = list.findIndex((t) => t.id === track.id);
    return index < 0 ? [] : [{ id, list, index }];
  });

  const fits = (n: number) =>
    placed.every(({ list, index }) => {
      const dest = list[index + n];
      return dest !== undefined && !dest.locked;
    });
  // Du décalage voulu vers 0 : le premier qui convient (borné, jamais sur une piste verrouillée).
  const wanted = to - from;
  const step = Math.sign(wanted);
  let n = wanted;
  while (n !== 0 && !fits(n)) n -= step;
  if (n === 0) return NONE;

  const targets = new Map<string, string>();
  for (const { id, list, index } of placed) {
    const dest = list[index + n];
    if (dest) targets.set(id, dest.id);
  }
  return { rows: n, targets };
}

/** Les `MoveClip` d'un glisser : une seule transaction, le décalage de temps pour tous. */
export function moveCommands(
  seq: Sequence,
  ids: readonly string[],
  deltaFlicks: number,
  targets: ReadonlyMap<string, string>,
) {
  const clips = seq.tracks.flatMap((t) => t.clips);
  const start = (id: string) => clips.find((c) => c.id === id)?.timeline_start ?? 0;
  const moveOf = (id: string) => ({
    type: "MoveClip" as const,
    clip: id,
    track: targets.get(id) ?? null,
    at: Math.max(0, start(id) + deltaFlicks),
  });
  const reps = onePerLinkGroup(seq, [...ids]);
  // Le représentant emmène son groupe lié dans le temps ; un partenaire qui change de piste
  // reçoit son propre `MoveClip` (même place, sa piste).
  const partners = reps.flatMap((rep) =>
    linkGroup(seq, rep).filter((id) => id !== rep && targets.has(id)),
  );
  return [...reps.map(moveOf), ...partners.map(moveOf)];
}
