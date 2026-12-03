import type { Command_Deserialize, MediaAsset, MediaRange } from "../../bindings";

/**
 * Moments du dérush (docs/ia/derush-et-effets-v1.md, partie A) : ce ne sont pas des objets à part
 * du modèle, mais les PLAGES des médias (gardé = `favorite`, à voir = `maybe`, écarté =
 * `rejected`). Les variantes d'un même moment partagent un `group`. Tout ici est PUR et testé :
 * regroupement, filtres, commandes d'un changement d'état ou de variante, touches du panneau.
 */

export type MomentState = "favorite" | "maybe" | "rejected";
export const MOMENT_STATES: readonly MomentState[] = ["favorite", "maybe", "rejected"];

/** Une plage d'état de dérush (les points I/O `marked` n'en sont pas). */
export type MomentRange = MediaRange & { kind: MomentState };

/** Un moment : la variante montrée en avant et les autres variantes du même groupe. */
export type MomentGroup = {
  /** Clé stable : le groupe, sinon l'id de la plage. */
  key: string;
  media: string;
  chosen: MomentRange;
  /** Les autres variantes, dans l'ordre du média. */
  variants: MomentRange[];
};

export function isMomentRange(range: MediaRange): range is MomentRange {
  return range.kind !== "marked";
}

/** Posée par le dérush de l'IA (sinon à la main). */
export function byAi(range: MediaRange): boolean {
  return range.by_ai === true;
}

const STATE_RANK: Record<MomentState, number> = { favorite: 0, maybe: 1, rejected: 2 };

/**
 * Regroupe les plages d'un média en moments : une plage sans groupe est un moment seul ; un
 * groupe montre en avant sa variante gardée, sinon à voir, sinon la première. Moments dans
 * l'ordre du média.
 */
export function groupMoments(media: string, ranges: readonly MediaRange[]): MomentGroup[] {
  const sorted = ranges.filter(isMomentRange).sort((a, b) => a.start - b.start || a.end - b.end);
  const byKey = new Map<string, MomentRange[]>();
  for (const range of sorted) {
    const key = range.group ? `g:${range.group}` : `r:${range.id}`;
    byKey.set(key, [...(byKey.get(key) ?? []), range]);
  }
  const groups: MomentGroup[] = [];
  for (const [key, members] of byKey) {
    const chosen = members.reduce((best, r) =>
      STATE_RANK[r.kind] < STATE_RANK[best.kind] ? r : best,
    );
    groups.push({ key, media, chosen, variants: members.filter((r) => r !== chosen) });
  }
  return groups.sort((a, b) => a.chosen.start - b.chosen.start);
}

/** Les moments d'un rush, pour le panneau. */
export type RushMoments = { asset: MediaAsset; groups: MomentGroup[] };

export function rushMoments(media: readonly MediaAsset[]): RushMoments[] {
  return media
    .map((asset) => ({ asset, groups: groupMoments(asset.id, asset.ranges ?? []) }))
    .filter((r) => r.groups.length > 0);
}

export type MomentFilter = {
  state: MomentState | "all";
  origin: "all" | "ai" | "manual";
  query: string;
};

export const NO_MOMENT_FILTER: MomentFilter = { state: "all", origin: "all", query: "" };

/** Minuscules sans accents : « écarté » se trouve en tapant « ecarte ». */
export function fold(text: string): string {
  return text
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();
}

/** Le moment passe-t-il les filtres ? L'état et la nature sont ceux de la variante en avant. */
export function momentMatches(
  group: MomentGroup,
  mediaName: string,
  filter: MomentFilter,
): boolean {
  if (filter.state !== "all" && group.chosen.kind !== filter.state) return false;
  if (filter.origin === "ai" && !byAi(group.chosen)) return false;
  if (filter.origin === "manual" && byAi(group.chosen)) return false;
  const query = fold(filter.query.trim());
  if (!query) return true;
  return [mediaName, group.chosen.label ?? ""].some((text) => fold(text).includes(query));
}

export function filterRushes(
  rushes: readonly RushMoments[],
  filter: MomentFilter,
  nameOf: (asset: MediaAsset) => string,
): RushMoments[] {
  return rushes
    .map((r) => ({
      asset: r.asset,
      groups: r.groups.filter((g) => momentMatches(g, nameOf(r.asset), filter)),
    }))
    .filter((r) => r.groups.length > 0);
}

/** Nombre de moments par état (variantes non comptées). */
export function countStates(rushes: readonly RushMoments[]): Record<MomentState, number> {
  const counts: Record<MomentState, number> = { favorite: 0, maybe: 0, rejected: 0 };
  for (const rush of rushes) for (const g of rush.groups) counts[g.chosen.kind] += 1;
  return counts;
}

/** La même plage, avec un autre état et une autre raison : tout le reste est gardé. */
function rewrite(
  media: string,
  range: MomentRange,
  kind: MomentState,
  label: string | null | undefined,
): Command_Deserialize {
  return {
    type: "SetMediaRange",
    media,
    id: range.id,
    kind,
    start: range.start,
    end: range.end,
    label: label ?? null,
    group: range.group ?? null,
    by_ai: byAi(range),
  };
}

/** Change l'état d'un moment (gardé, à voir, écarté). Aucune commande s'il l'a déjà. */
export function stateCommands(group: MomentGroup, kind: MomentState): Command_Deserialize[] {
  if (group.chosen.kind === kind) return [];
  return [rewrite(group.media, group.chosen, kind, group.chosen.label)];
}

/**
 * Choisit une autre variante : elle passe gardée, celle d'avant écartée, en UNE transaction. La
 * raison du moment suit la variante en avant (les deux libellés s'échangent).
 */
export function chooseVariantCommands(
  group: MomentGroup,
  variantId: string,
): Command_Deserialize[] {
  const variant = group.variants.find((v) => v.id === variantId);
  if (!variant) return [];
  return [
    rewrite(group.media, variant, "favorite", group.chosen.label),
    rewrite(group.media, group.chosen, "rejected", variant.label),
  ];
}

/**
 * Applique les commandes de plages d'une proposition aux médias, sans rien écrire : l'aperçu du
 * dérush avant « Appliquer ». Les autres commandes sont ignorées.
 */
export function withRangeCommands(
  media: readonly MediaAsset[],
  list: readonly Command_Deserialize[],
): MediaAsset[] {
  const ranges = new Map<string, MediaRange[]>(media.map((m) => [m.id, [...(m.ranges ?? [])]]));
  for (const c of list) {
    if (c.type === "RemoveMediaRange") {
      ranges.set(
        c.media,
        (ranges.get(c.media) ?? []).filter((r) => r.id !== c.id),
      );
    } else if (c.type === "SetMediaRange") {
      const next: MediaRange = {
        id: c.id,
        kind: c.kind,
        start: c.start,
        end: c.end,
        label: c.label ?? "",
        ...(c.group ? { group: c.group } : {}),
        by_ai: c.by_ai === true,
      };
      const list = ranges.get(c.media) ?? [];
      const at = list.findIndex((r) => r.id === c.id);
      ranges.set(c.media, at < 0 ? [...list, next] : list.map((r, i) => (i === at ? next : r)));
    }
  }
  return media.map((m) => ({ ...m, ranges: ranges.get(m.id) ?? [] }));
}

/**
 * Les commandes de plages rejouées sur les médias ACTUELS : le dérush a tourné sur le projet de
 * son lancement. Un média retiré depuis perd ses commandes, une plage déjà retirée n'est plus
 * retirée (sinon toute la transaction est refusée).
 */
export function onCurrentMedia(
  media: readonly MediaAsset[],
  list: readonly Command_Deserialize[],
): Command_Deserialize[] {
  const ranges = new Map(media.map((m) => [m.id, new Set((m.ranges ?? []).map((r) => r.id))]));
  return list.filter((c) => {
    if (c.type === "RemoveMediaRange") return ranges.get(c.media)?.has(c.id) === true;
    if (c.type === "SetMediaRange") return ranges.has(c.media);
    return true;
  });
}

/** Ce que fait une touche dans la liste des moments. */
export type MomentKey = MomentState | "next" | "previous" | "play";

/**
 * G garder, V à voir, X écarter, flèches suivant / précédent, Entrée lire. Une touche avec Cmd,
 * Ctrl ou Alt reste aux raccourcis de l'app.
 */
export function momentKey(e: {
  key: string;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
}): MomentKey | null {
  if (e.metaKey || e.ctrlKey || e.altKey) return null;
  switch (e.key.toLowerCase()) {
    case "g":
      return "favorite";
    case "v":
      return "maybe";
    case "x":
      return "rejected";
    case "arrowdown":
      return "next";
    case "arrowup":
      return "previous";
    case "enter":
      return "play";
    default:
      return null;
  }
}
