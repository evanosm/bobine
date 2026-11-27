import type { Clip, Crop, MediaAsset, Sequence } from "../../../bindings";
import { behaviorMotionAt } from "../../../project/behaviors";
import { activeCamera, cameraFrame } from "../../../project/camera";
import { mediaOf } from "../../../project/clipSource";
import { motionAt, numberAt } from "../../../project/motion";
import { applyFrame, type ParentFrame, parentFrameAt, thenFrame } from "../../../project/parenting";
import { shapeBounds } from "../../../project/shapes";
import { FIT_VIEW, type ViewerView, frameRect as viewFrameRect } from "../../viewer/viewerView";
import type { Rect } from "./timelinePick";

/**
 * Calques du viewer pointables en mode sélection (V2) : test de position sur les rectangles de
 * composition, calculés comme le rendu (`crates/render/src/layout.rs::layer_matrix`) : le média
 * est ajusté au cadre, puis échelle, rotation autour de l'ancre et position. Rotation comprise,
 * le rectangle renvoyé est la boîte englobante. Testé dans `viewerPick.test.ts`.
 */
export type Layer = {
  clip: Clip;
  /** Boîte englobante à l'écran (rotation comprise). */
  rect: Rect;
  /** Rectangle orienté à l'écran : centre, taille avant rotation et angle (degrés, horaire). */
  box: OrientedBox;
  /** Rectangle orienté de l'image ENTIÈRE (sans recadrage) : repère des fractions de `Crop`. */
  fullBox: OrientedBox;
  /** Ajustement du média au cadre (1 pour un texte ou une forme) : taille = fit × échelle. */
  fit: number;
  /** Index de la piste du clip dans `sequence.tracks`. */
  trackIndex: number;
  /** Taille du calque dans le repère de ses masques (0.3) : pixels source, ou de séquence pour un dessin. */
  base: { width: number; height: number };
  /** Repère de ses parents (0.5) puis de la caméra (0.6-C) : identité sans eux. Les gestes y ramènent leurs déplacements. */
  parent: ParentFrame;
};

export { numberAt, vecAt } from "../../../project/motion";

/** Côté du carré d'un objet nul sélectionné (0.5), en part du petit côté de la séquence. */
const NULL_SIZE = 0.12;

export type OrientedBox = {
  cx: number;
  cy: number;
  width: number;
  height: number;
  rotation: number;
};

/** Point (x, y) dans le repère du rectangle : (0, 0) = coin haut-gauche, (1, 1) = bas-droite. */
export function boxLocal(box: OrientedBox, x: number, y: number): { u: number; v: number } {
  const a = (-box.rotation * Math.PI) / 180;
  const dx = x - box.cx;
  const dy = y - box.cy;
  const lx = dx * Math.cos(a) - dy * Math.sin(a);
  const ly = dx * Math.sin(a) + dy * Math.cos(a);
  return { u: lx / Math.max(1e-6, box.width) + 0.5, v: ly / Math.max(1e-6, box.height) + 0.5 };
}

/** Partie visible d'un rectangle après recadrage (fractions de l'image entière). */
export function croppedBox(full: OrientedBox, crop: Crop | null): OrientedBox {
  const left = crop?.left ?? 0;
  const top = crop?.top ?? 0;
  const right = crop?.right ?? 0;
  const bottom = crop?.bottom ?? 0;
  const center = boxPoint(full, (left + 1 - right) / 2, (top + 1 - bottom) / 2);
  return {
    cx: center.x,
    cy: center.y,
    width: full.width * Math.max(0, 1 - left - right),
    height: full.height * Math.max(0, 1 - top - bottom),
    rotation: full.rotation,
  };
}

/** Point du repère du rectangle (u, v) à l'écran. */
export function boxPoint(box: OrientedBox, u: number, v: number): { x: number; y: number } {
  const a = (box.rotation * Math.PI) / 180;
  const lx = (u - 0.5) * box.width;
  const ly = (v - 0.5) * box.height;
  return {
    x: box.cx + lx * Math.cos(a) - ly * Math.sin(a),
    y: box.cy + lx * Math.sin(a) + ly * Math.cos(a),
  };
}

/**
 * Rectangle du cadre de la séquence dans la zone du viewer (bandes comprises), selon le zoom et
 * le déplacement du viewer (`viewerView.ts`). Par défaut : ajusté.
 */
export function frameRect(
  sequence: Sequence,
  area: Rect,
  view: ViewerView = FIT_VIEW,
  dpr = 1,
): Rect {
  return viewFrameRect(area, sequence, view, dpr);
}

/**
 * Calques visibles à l'instant `seconds`, du dessus (premier) au dessous : les pistes sont
 * rangées dans l'ordre d'affichage, la plus haute passe au-dessus (comme
 * `editor_core::playback::video_layers_at`). Clips actifs et non transparents seulement.
 */
export function viewerLayers(
  sequence: Sequence,
  media: MediaAsset[],
  seconds: number,
  area: Rect,
  flicksPerSecond: number,
  /** Taille en pixels de séquence des clips texte et forme (V3), mesurée par Rust. */
  graphics: ReadonlyMap<string, { width: number; height: number }> = new Map(),
  /** Zoom et déplacement du viewer, et devicePixelRatio. */
  view: ViewerView = FIT_VIEW,
  dpr = 1,
  /** Objets nuls (0.5) à montrer : invisibles à l'image, ils n'ont de poignées que sélectionnés. */
  nulls: ReadonlySet<string> = new Set(),
  /** Autolayout (0.6-G) : places des enfants rangés et boîtes des groupes, calculées par Rust. */
  layout: LayoutView = NO_LAYOUT,
): Layer[] {
  const frame = frameRect(sequence, area, view, dpr);
  const toScreen = frame.width / sequence.width;
  const now = Math.round(seconds * flicksPerSecond);
  const layers: Layer[] = [];
  const camera = activeCamera(sequence, now);
  // Pistes vidéo, dans l'ordre d'affichage.
  for (const [trackIndex, track] of sequence.tracks.entries()) {
    if (track.kind !== "video" || track.muted) continue;
    const clip = track.clips.find(
      (c) => c.enabled && c.timeline_start <= now && now < c.timeline_start + c.duration,
    );
    if (!clip) continue;
    const isNull = clip.source.type === "null";
    if (isNull && !nulls.has(clip.id)) continue;
    // Média : ajusté au cadre. Texte ou forme (V3) : taille propre, en pixels de séquence.
    // Nul : un carré fixe, mis à l'échelle et tourné comme lui.
    // Calque seul d'un SVG (0.6-D) : taille propre mesurée par Rust, comme un texte.
    const mediaId = clip.props.svg_layer == null ? mediaOf(clip) : null;
    const nullSide = Math.round(Math.min(sequence.width, sequence.height) * NULL_SIZE);
    const local = now - clip.timeline_start;
    // Forme (0.6) : sa boîte à l'instant (une taille animée suit l'image), calculée ici.
    const info = isNull
      ? { width: nullSide, height: nullSide }
      : mediaId
        ? media.find((m) => m.id === mediaId)?.info
        : clip.source.type === "group"
          ? layout.groups.get(clip.id)
          : clip.source.type === "shape"
            ? shapeBounds(clip.source, local)
            : graphics.get(clip.id);
    if (!info || info.width === 0 || info.height === 0) continue;
    if (!isNull && numberAt(clip.props.opacity, local) <= 0) continue;
    // Parents (places de l'autolayout comprises), puis caméra (0.6-C), comme `VideoLayer.parent`.
    const parent = thenFrame(
      parentFrameAt(sequence, clip, now, layout.offsets),
      cameraFrame(camera, trackIndex, clip),
    );
    const own = motionAt(clip, local);
    // Comportements (0.6) ajoutés au transform propre, avant les parents (`layer_for`).
    const extra = behaviorMotionAt(clip, local);
    const { anchor, scaleXy } = own;
    const scale = own.scale * extra.scale;
    const rotation = own.rotation + extra.rotation;
    // Place donnée par l'autolayout (0.6-G), sous les keyframes de l'enfant (`layer_for`).
    const slot = layout.offsets.get(clip.id) ?? { x: 0, y: 0 };
    const position = {
      x: slot.x + own.position.x + extra.dx,
      y: slot.y + own.position.y + extra.dy,
    };
    const fit = mediaId ? Math.min(sequence.width / info.width, sequence.height / info.height) : 1;
    const k = fit * scale;
    const sin = Math.sin((rotation * Math.PI) / 180);
    const cos = Math.cos((rotation * Math.PI) / 180);
    // Coins en pixels de séquence, centre du cadre = origine (comme `layer_matrix`).
    const corners = [
      [-0.5, -0.5],
      [0.5, -0.5],
      [0.5, 0.5],
      [-0.5, 0.5],
    ].map(([u = 0, v = 0]) => {
      const lx = k * scaleXy.x * (u * info.width - anchor.x);
      const ly = k * scaleXy.y * (v * info.height - anchor.y);
      // Puis le repère des parents (0.5), comme `Placement.parent` au rendu.
      return applyFrame(parent, {
        x: position.x + fit * anchor.x + cos * lx - sin * ly,
        y: position.y + fit * anchor.y + sin * lx + cos * ly,
      });
    });
    const [c0, c1, , c3] = corners;
    if (!c0 || !c1 || !c3) continue;
    const mid = (v: (p: { x: number; y: number }) => number) =>
      corners.reduce((sum, c) => sum + v(c), 0) / 4;
    // `OrientedBox` n'a pas de biais : taille des côtés transformés, angle du côté du haut.
    const full: OrientedBox = {
      cx: frame.x + frame.width / 2 + mid((c) => c.x) * toScreen,
      cy: frame.y + frame.height / 2 + mid((c) => c.y) * toScreen,
      width: Math.hypot(c1.x - c0.x, c1.y - c0.y) * toScreen,
      height: Math.hypot(c3.x - c0.x, c3.y - c0.y) * toScreen,
      rotation: rotation + parent.rotation,
    };
    // Le recadrage (V4) masque l'image sans la déplacer : on montre et on attrape la partie
    // visible, et la boîte englobante est celle de cette partie.
    const box = croppedBox(full, clip.props.crop ?? null);
    const visible = [
      boxPoint(box, 0, 0),
      boxPoint(box, 1, 0),
      boxPoint(box, 1, 1),
      boxPoint(box, 0, 1),
    ];
    const xs = visible.map((c) => c.x);
    const ys = visible.map((c) => c.y);
    const left = Math.min(...xs);
    const top = Math.min(...ys);
    layers.push({
      clip,
      rect: { x: left, y: top, width: Math.max(...xs) - left, height: Math.max(...ys) - top },
      box,
      fullBox: full,
      fit,
      trackIndex,
      base: { width: info.width, height: info.height },
      parent,
    });
  }
  return layers;
}

/** Le calque le plus haut sous le point (x, y), ou `null`. Suit la rotation du calque. */
export function layerAt(layers: Layer[], x: number, y: number): Layer | null {
  return (
    layers.find((l) => {
      const { u, v } = boxLocal(l.box, x, y);
      return u >= 0 && u <= 1 && v >= 0 && v <= 1;
    }) ?? null
  );
}

/** Autolayout (0.6-G) vu par le viewer : places des enfants et boîtes des groupes (IPC `layout_boxes`). */
export type LayoutView = {
  offsets: ReadonlyMap<string, { x: number; y: number }>;
  groups: ReadonlyMap<string, { width: number; height: number }>;
};

export const NO_LAYOUT: LayoutView = { offsets: new Map(), groups: new Map() };
