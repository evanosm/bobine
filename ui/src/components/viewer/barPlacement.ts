import type { Clip, Sequence } from "../../bindings";
import { mediaOf } from "../../project/clipSource";
import type { OrientedBox } from "../ai/pick/viewerPick";
import type { Rect } from "./transformGesture";

/**
 * Mini-barre de la sélection (Scène, 0.6.1) : trois actions au plus, accrochées au-dessus du
 * calque choisi dans le viewer. Ce module est pur (testé) : quel calque la porte, quelles
 * actions selon sa nature, où la poser, de quel côté va la poignée de rotation.
 */
export type MiniItem =
  | "style"
  | "animate"
  | "ask"
  | "cut"
  | "speed"
  | "fade"
  | "frame"
  | "effects"
  | "ungroup";

/** Écart entre la barre et le calque, et marge gardée au bord de l'image (px CSS). */
export const MINI_BAR_GAP = 12;
const EDGE = 8;

/**
 * Le clip qui porte la mini-barre : le SEUL clip image sélectionné (un média lié garde son son
 * à côté), s'il est à l'image sous la tête de lecture (même règle que les calques du viewer).
 */
export function miniBarClip(sequence: Sequence, selection: string[], now: number): Clip | null {
  const visuals = sequence.tracks
    .filter((tr) => tr.kind === "video")
    .flatMap((tr) =>
      tr.clips.filter((c) => selection.includes(c.id)).map((clip) => ({ clip, tr })),
    );
  const only = visuals.length === 1 ? visuals[0] : undefined;
  if (!only || only.tr.muted || !only.clip.enabled) return null;
  const { clip } = only;
  return clip.timeline_start <= now && now < clip.timeline_start + clip.duration ? clip : null;
}

/**
 * Actions selon la nature du calque (« Demander » seulement quand Bob existe) :
 * - texte, forme : Style, Animer | Demander ;
 * - vidéo : Scinder, Vitesse, Fondu ; image fixe (pas de vitesse) : Scinder, Animer, Fondu ;
 * - groupe : Animer, Dissocier | Demander ; caméra : Cadre, Animer | Demander ;
 * - calque d'effets : Effets, Animer | Demander ; nul : Animer | Demander.
 */
export function miniBarItems(clip: Clip, still: boolean, bob: boolean): MiniItem[] {
  const ask: MiniItem[] = bob ? ["ask"] : [];
  switch (clip.source.type) {
    case "text":
    case "shape":
      return ["style", "animate", ...ask];
    case "media":
      return still ? ["cut", "animate", "fade"] : ["cut", "speed", "fade"];
    case "group":
      return ["animate", "ungroup", ...ask];
    case "camera":
      return ["frame", "animate", ...ask];
    case "adjustment":
      return ["effects", "animate", ...ask];
    case "null":
      return ["animate", ...ask];
  }
}

/** Borne `value` dans [min, max] ; si la place manque, `min` gagne. */
function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(value, max));
}

/** Hauteur gardée en bas de la toile pour la barre de lecture (px CSS). */
const TRANSPORT_BAR = 56;

/**
 * Zone où la mini-barre peut se poser (plan de travail, 0.6.2) : toute la toile, hors barre de
 * lecture. Pas le cadre de l'image : un calque qui dépasse du cadre garde sa mini-barre.
 */
export function workSurface(viewer: { width: number; height: number }): Rect {
  return { x: 0, y: 0, width: viewer.width, height: Math.max(0, viewer.height - TRANSPORT_BAR) };
}

/**
 * Place de la barre (coin haut-gauche, relatif au viewer) : centrée au-dessus du calque à
 * `MINI_BAR_GAP` ; sous lui s'il n'y a pas la place en haut ; sinon en haut de la toile. Elle
 * reste toujours dans `workSurface`.
 */
export function miniBarPlace(
  layer: Rect,
  image: Rect,
  bar: { width: number; height: number },
): Rect & { side: "above" | "below" } {
  const top = image.y + EDGE;
  const bottom = image.y + image.height - EDGE - bar.height;
  const x = clamp(
    layer.x + layer.width / 2 - bar.width / 2,
    image.x + EDGE,
    image.x + image.width - EDGE - bar.width,
  );
  const above = layer.y - MINI_BAR_GAP - bar.height;
  const below = layer.y + layer.height + MINI_BAR_GAP;
  if (above >= top) return { x, y: above, ...bar, side: "above" };
  if (below <= bottom) return { x, y: below, ...bar, side: "below" };
  return { x, y: clamp(above, top, bottom), ...bar, side: "above" };
}

/**
 * La poignée de rotation passe sous le cadre du calque (repère du calque) quand, au-dessus,
 * elle sortirait du viewer ou tomberait sous la mini-barre. Si les deux côtés sont pris, elle
 * reste là où elle ne sort pas du viewer.
 */
export function rotateHandleBelow(
  box: OrientedBox,
  viewer: { width: number; height: number },
  bar: Rect | null,
  offset: number,
): boolean {
  const reach = box.height / 2 + offset - 6;
  const r = (box.rotation * Math.PI) / 180;
  const dx = reach * Math.sin(r);
  const dy = reach * Math.cos(r);
  const top = { x: box.cx + dx, y: box.cy - dy };
  const bottom = { x: box.cx - dx, y: box.cy + dy };
  const outside = (p: { x: number; y: number }) =>
    p.x < EDGE || p.y < EDGE || p.x > viewer.width - EDGE || p.y > viewer.height - EDGE;
  // Zone de clic de la poignée (~22 px) comprise.
  const underBar = (p: { x: number; y: number }) =>
    bar !== null &&
    p.x >= bar.x - 11 &&
    p.x <= bar.x + bar.width + 11 &&
    p.y >= bar.y - 11 &&
    p.y <= bar.y + bar.height + 11;
  if (!outside(top) && !underBar(top)) return false;
  if (!outside(bottom) && !underBar(bottom)) return true;
  return outside(top);
}

/** Image fixe (ou calque d'un SVG) : un média qui n'est pas une vidéo n'a pas de vitesse. */
export function isStill(
  clip: Clip,
  media: { id: string; info?: { kind: string } | null | undefined }[],
): boolean {
  const id = mediaOf(clip);
  return id !== null && media.find((m) => m.id === id)?.info?.kind !== "video";
}
