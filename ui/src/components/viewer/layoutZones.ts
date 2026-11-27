import type { Rect } from "../ai/pick/timelinePick";

/**
 * Zones d'écart et de marges d'un groupe rangé dans le viewer (0.6-G), comme les zones roses de
 * Figma : géométrie PURE (testée). La mise en page elle-même vient de Rust : ici, on ne fait que
 * dessiner autour des boîtes déjà rangées, et traduire un glissement en valeur.
 */
export type PaddingSide = "top" | "right" | "bottom" | "left";

export type Zone = { kind: "padding"; side: PaddingSide; rect: Rect } | { kind: "gap"; rect: Rect };

export type Padding = Record<PaddingSide, number>;

/**
 * Zones d'un groupe : `box` = sa boîte à l'écran (sans rotation), `padding` en pixels de séquence,
 * `children` = boîtes à l'écran des enfants rangés, dans l'ordre de la mise en page.
 */
export function groupZones(
  box: Rect,
  padding: Padding,
  children: Rect[],
  row: boolean,
  toScreen: number,
): Zone[] {
  const p = {
    top: padding.top * toScreen,
    right: padding.right * toScreen,
    bottom: padding.bottom * toScreen,
    left: padding.left * toScreen,
  };
  // Une marge nulle reste attrapable : une bande de 6 px au bord intérieur.
  const MIN = 6;
  const zones: Zone[] = [
    { kind: "padding", side: "top", rect: { ...box, height: Math.max(MIN, p.top) } },
    {
      kind: "padding",
      side: "bottom",
      rect: {
        ...box,
        y: box.y + box.height - Math.max(MIN, p.bottom),
        height: Math.max(MIN, p.bottom),
      },
    },
    { kind: "padding", side: "left", rect: { ...box, width: Math.max(MIN, p.left) } },
    {
      kind: "padding",
      side: "right",
      rect: {
        ...box,
        x: box.x + box.width - Math.max(MIN, p.right),
        width: Math.max(MIN, p.right),
      },
    },
  ];
  const inner = {
    x: box.x + p.left,
    y: box.y + p.top,
    width: Math.max(0, box.width - p.left - p.right),
    height: Math.max(0, box.height - p.top - p.bottom),
  };
  for (let i = 1; i < children.length; i++) {
    const a = children[i - 1];
    const b = children[i];
    if (!a || !b) continue;
    if (row) {
      const from = a.x + a.width;
      const to = b.x;
      // Retour à la ligne : b commence une autre ligne, pas d'écart entre eux.
      if (to < from - 0.5) continue;
      const mid = (from + to) / 2;
      const width = Math.max(MIN, to - from);
      zones.push({
        kind: "gap",
        rect: { x: mid - width / 2, y: inner.y, width, height: inner.height },
      });
    } else {
      const from = a.y + a.height;
      const to = b.y;
      if (to < from - 0.5) continue;
      const mid = (from + to) / 2;
      const height = Math.max(MIN, to - from);
      zones.push({
        kind: "gap",
        rect: { x: inner.x, y: mid - height / 2, width: inner.width, height },
      });
    }
  }
  return zones;
}

/**
 * Nouvelle valeur d'une marge ou de l'écart après un glissement de (dx, dy) pixels d'écran :
 * tirer une marge vers l'intérieur l'agrandit, tirer l'écart dans le sens de la direction aussi.
 * Arrondie au pixel de séquence, jamais négative.
 */
export function draggedValue(
  zone: Zone,
  start: number,
  dx: number,
  dy: number,
  row: boolean,
  toScreen: number,
): number {
  const k = 1 / Math.max(1e-6, toScreen);
  let delta: number;
  if (zone.kind === "gap") delta = (row ? dx : dy) * k;
  else if (zone.side === "top") delta = dy * k;
  else if (zone.side === "bottom") delta = -dy * k;
  else if (zone.side === "left") delta = dx * k;
  else delta = -dx * k;
  return Math.max(0, Math.round(start + delta));
}

/** Le côté opposé (Alt : les deux marges ensemble, comme Figma). */
export function oppositeSide(side: PaddingSide): PaddingSide {
  return ({ top: "bottom", bottom: "top", left: "right", right: "left" } as const)[side];
}

/**
 * Place d'insertion d'un enfant glissé (0 = premier) parmi ses voisins (boîtes à l'écran, dans
 * l'ordre, SANS l'enfant glissé) : avant le premier voisin dont le centre dépasse le pointeur.
 */
export function insertionIndex(siblings: Rect[], pointer: { x: number; y: number }, row: boolean) {
  const at = row ? pointer.x : pointer.y;
  const index = siblings.findIndex((r) => (row ? r.x + r.width / 2 : r.y + r.height / 2) > at);
  return index === -1 ? siblings.length : index;
}

/** Ligne d'insertion à l'écran pour `index` : entre deux voisins (ou au bord du premier, du dernier). */
export function insertionLine(siblings: Rect[], index: number, row: boolean): Rect | null {
  const before = siblings[index - 1];
  const after = siblings[index];
  if (!before && !after) return null;
  if (row) {
    const x =
      before && after
        ? (before.x + before.width + after.x) / 2
        : after
          ? after.x - 4
          : (before?.x ?? 0) + (before?.width ?? 0) + 4;
    const ref = after ?? before;
    return { x: x - 1, y: ref?.y ?? 0, width: 2, height: ref?.height ?? 0 };
  }
  const y =
    before && after
      ? (before.y + before.height + after.y) / 2
      : after
        ? after.y - 4
        : (before?.y ?? 0) + (before?.height ?? 0) + 4;
  const ref = after ?? before;
  return { x: ref?.x ?? 0, y: y - 1, width: ref?.width ?? 0, height: 2 };
}
