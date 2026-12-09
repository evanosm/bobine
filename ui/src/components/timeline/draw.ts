import type {
  Clip,
  Easing,
  Marker,
  MediaKind,
  PropPath,
  Rational,
  Sequence,
  TrackKind,
} from "../../bindings";
import i18n from "../../i18n";
import { animatedProps, keysOf, refKey } from "../../project/animation";
import { mediaOf } from "../../project/clipSource";
import {
  fadeGain,
  fadeSeconds,
  isRetimed,
  meanRate,
  rateLabel,
  sourceTimeAt,
} from "../../project/clipTiming";
import { compositionCacheStore } from "../../project/compositionCache";
import { ease, type KeyShape, keyShape } from "../../project/easings";
import { thumbnail, waveform } from "../../project/mediaAssets";
import { flicksToSeconds, formatTimecode, frameSeconds, secondsToFlicks } from "../../time";
import { proposalZone } from "./bandDraw";
import {
  CHEVRON_MIN_WIDTH,
  CHEVRON_SIZE,
  type ClipDetail,
  CUE_INSET,
  clipDetail,
  clipStart,
  groupIconRect,
  LANE_HEIGHT,
  markerAnchor,
  markerClip,
  miniBarRect,
  parentGroup,
  type Row,
  RULER_HEIGHT,
  rowSpan,
  rulerStep,
  timeToX,
  transitionSpan,
  type View,
  VOLUME_RANGE,
  volumeToY,
} from "./geometry";
import { BLOCK_EDGE_GAP } from "./keyScale";
import type { ProposalPreview } from "./proposalPreview";
import { roundRectPath } from "./roundRectPath";
import { glidedStart, type Settle } from "./settle";

/**
 * Dessin de la timeline sur un canvas 2D (knowledge/04 : pas un élément DOM par clip). Seul
 * ce qui est visible est dessiné : la timeline reste fluide avec des centaines de clips.
 * Couleurs : tokens de la DA (knowledge/11, « Application aux zones clés »), lus dans le CSS.
 */
export type Palette = Record<
  | "bg"
  | "surface"
  | "border"
  | "borderStrong"
  | "fg"
  | "fgMuted"
  | "fgSubtle"
  | "clipVideo"
  | "clipAudio"
  | "clipGraphic"
  | "clipCaption"
  | "clipVolume"
  | "clipEdge"
  | "clipLabel"
  | "hover"
  | "waveform"
  | "accent"
  | "marker"
  | "lane"
  | "info"
  | "accentTint"
  | "labelBand"
  | "onAccent"
  | "ok"
  | "warning"
  | "danger",
  string
>;

export function readPalette(): Palette {
  const css = getComputedStyle(document.documentElement);
  const v = (name: string) => css.getPropertyValue(name).trim();
  return {
    bg: v("--color-bg"),
    surface: v("--color-surface"),
    border: v("--color-border"),
    borderStrong: v("--color-border-strong"),
    fg: v("--color-fg"),
    fgMuted: v("--color-fg-muted"),
    fgSubtle: v("--color-fg-subtle"),
    clipVideo: v("--color-clip-video"),
    clipAudio: v("--color-clip-audio"),
    clipGraphic: v("--color-clip-graphic"),
    clipCaption: v("--color-clip-caption"),
    clipVolume: v("--color-clip-volume"),
    clipEdge: v("--color-clip-edge"),
    clipLabel: v("--color-clip-label"),
    hover: v("--color-hover"),
    waveform: v("--color-waveform"),
    accent: v("--color-accent"),
    marker: v("--color-marker"),
    lane: v("--color-timeline-lane"),
    info: v("--color-info"),
    accentTint: v("--color-accent-tint"),
    labelBand: v("--color-clip-label-band"),
    onAccent: v("--color-accent-fg"),
    ok: v("--color-ok"),
    warning: v("--color-warning"),
    danger: v("--color-danger"),
  };
}

/** Clip en cours de déplacement ou de trim, dessiné à sa position prévue. */
export type Ghost = { clip: Clip; row: Row; start: number; end: number; sourceIn: number };

export type Overlay = {
  ghosts: Ghost[];
  /** Clips d'origine des fantômes : estompés pendant le glissement. */
  dimmed: ReadonlySet<string>;
  snapAt: number | null;
  bladeAt: number | null;
  marquee: { x0: number; y0: number; x1: number; y1: number } | null;
  hoverEdge: { clipId: string; zone: "start" | "end" } | null;
  /** Marqueur glissé : sa position prévue. */
  markerDrag: { id: string; time: number } | null;
  /** Étiquette près du premier fantôme (ex. « Insérer : la suite recule »). */
  label: string | null;
  /** Fondu en cours de réglage (V4) : sa durée prévue et l'infobulle. */
  fade: { clipId: string; edge: "in" | "out"; seconds: number; label: string } | null;
  /** Ligne de volume glissée (V4) : décalage prévu en dB. */
  volume: { clipId: string; deltaDb: number; label: string } | null;
  /** Poignée de fondu sous le pointeur (V4). */
  hoverFade: { clipId: string; edge: "in" | "out" } | null;
  /** Clip survolé : ses poignées de fondu apparaissent (V4). */
  hoverClip: string | null;
  /** Coupe visée par une transition glissée depuis le panneau Transitions (V4). */
  transitionTarget: { trackId: string; at: number } | null;
  /** Clip visé par un effet glissé depuis le panneau Effets (0.5) : contour d'accent. */
  effectTarget: string | null;
  /** Bord de transition sous le pointeur : ses deux poignées apparaissent (US-3.8). */
  hoverTransition: string | null;
  /** Durée d'une transition en cours de réglage par un bord (US-3.8) et l'infobulle. */
  transitionDrag: { id: string; seconds: number; label: string } | null;
  /**
   * Keyframes en cours de glissement ou d'étirement (V5) : clés `refKey` déplacées et leur
   * nouvel instant (secondes, relatif au clip).
   */
  keys: { moved: ReadonlySet<string>; to: (clip: Clip, local: number) => number } | null;
  /** Infobulle libre (décalage d'un glissement de keyframes, V5), en pixels du canvas. */
  tip: { x: number; y: number; text: string } | null;
  /** Indice des modificateurs sous l'étiquette (« Ctrl : la suite suit », audit P1-4). */
  hint: string | null;
  /** Le geste est refusé (pas de place) : étiquette en rouge, petit « non » à l'instant donné. */
  refusedAt: number | null;
  /** Dépôt en insertion : trait d'insertion sur la piste, à cet instant (secondes). */
  insertAt: { row: Row; at: number } | null;
  /** Dépôt qui créera une piste : rangée fantôme, au-dessus (`top`) ou sous les pistes. */
  newTrack: { kind: TrackKind; above: boolean } | null;
  /** Coupe survolée avec l'outil Sélection : le roll y est proposé (audit P2-3). */
  hoverCut: { trackId: string; at: number } | null;
};

export const EMPTY_OVERLAY: Overlay = {
  ghosts: [],
  dimmed: new Set(),
  snapAt: null,
  bladeAt: null,
  marquee: null,
  hoverEdge: null,
  markerDrag: null,
  label: null,
  fade: null,
  volume: null,
  hoverFade: null,
  hoverClip: null,
  transitionTarget: null,
  effectTarget: null,
  hoverTransition: null,
  transitionDrag: null,
  keys: null,
  tip: null,
  hint: null,
  refusedAt: null,
  insertAt: null,
  newTrack: null,
  hoverCut: null,
};

/** Durée du petit « non » d'un refus (secousse horizontale amortie). */
export const REFUSE_MS = 240;

/** Décalage horizontal de la secousse de refus (pixels), amorti jusqu'à 0. */
export function refuseOffset(elapsedMs: number): number {
  if (elapsedMs <= 0 || elapsedMs >= REFUSE_MS) return 0;
  const t = elapsedMs / REFUSE_MS;
  return Math.sin(t * Math.PI * 4) * 4 * (1 - t);
}

export type Scene = {
  sequence: Sequence | null;
  rows: Row[];
  view: View;
  fps: Rational;
  selected: ReadonlySet<string>;
  selectedMarker: string | null;
  /** Points d'entrée et de sortie (secondes). */
  inOut: { in: number | null; out: number | null };
  /**
   * Proposition en prévisualisation (IA) : zones retirées (secondes), clips modifiés, et,
   * hachurés à leur place, les clips prévus et les coupes prévues (refonte, lot 3).
   */
  proposal:
    | (Pick<ProposalPreview, "cuts" | "changed"> &
        Partial<Pick<ProposalPreview, "planned" | "splits">>)
    | null;
  palette: Palette;
  overlay: Overlay;
  /** Nom de fichier et nature de chaque média. */
  media: Map<string, { name: string; kind: MediaKind }>;
  /** Étiquette d'un clip texte ou forme (V3) : son texte, ou le type de forme traduit. */
  graphicLabel?: (clip: Clip) => string;
  /** Clips tout juste posés ou déplacés : contour d'accent qui s'efface (0 à 1). */
  landed?: { isLanded: (clipId: string) => boolean; progress: number } | null;
  /** Ressort de la suppression des silences en cours (V0), sinon absent. */
  settle?: { before: Settle["before"]; progress: number } | null;
  /** Transition sélectionnée (V4). */
  selectedTransition?: string | null;
  /** Espace vide sélectionné (flicks) : Suppr le referme. */
  selectedGap?: { track: string; start: number; end: number } | null;
  /** Ligne d'opacité sur les clips vidéo (option d'affichage, V4). */
  showOpacity?: boolean;
  /** Clips dont les lignes de propriétés sont dépliées (V5). */
  expanded?: ReadonlySet<string>;
  /** Keyframes sélectionnées (clés `refKey`, V5). */
  selectedKeys?: ReadonlySet<string>;
};

/**
 * Début affiché d'un clip : sa vraie position, ou, pendant le ressort de la suppression des
 * silences (V0, `settle.ts`), une position entre l'ancienne et la nouvelle.
 */
function shownStart(scene: Scene, clip: Clip, track: string): number {
  // Un clip posé à la main est déjà à sa place : seul ce qu'il a décalé glisse.
  if (scene.landed?.isLanded(clip.id)) return flicksToSeconds(clip.timeline_start);
  return glidedStart(clip, track, scene.settle);
}

export function drawTimeline(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  scene: Scene,
): void {
  const { palette: p, view } = scene;
  ctx.clearRect(0, 0, width, height);
  ctx.fillStyle = p.surface;
  ctx.fillRect(0, 0, width, height);

  // Pistes.
  ctx.save();
  ctx.beginPath();
  ctx.rect(0, RULER_HEIGHT, width, height - RULER_HEIGHT);
  ctx.clip();
  for (const row of scene.rows) {
    const y = RULER_HEIGHT + row.top - view.scrollY;
    if (y > height || y + rowSpan(row) < RULER_HEIGHT) continue;
    ctx.fillStyle = p.lane;
    ctx.fillRect(0, y, width, row.height - 1);
    const gap = scene.selectedGap;
    if (gap && gap.track === row.track.id) {
      const x0 = timeToX(flicksToSeconds(gap.start), view);
      const x1 = timeToX(flicksToSeconds(gap.end), view);
      ctx.fillStyle = p.accentTint;
      roundRect(ctx, x0 + 1, y + 1, Math.max(2, x1 - x0 - 2), row.height - 3, CLIP_RADIUS);
      ctx.fill();
    }
    for (const clip of row.track.clips) {
      const start = shownStart(scene, clip, row.track.id);
      const end = start + flicksToSeconds(clip.duration);
      const dimmed = scene.overlay.dimmed.has(clip.id);
      if (dimmed) ctx.globalAlpha = 0.3;
      drawClip(ctx, scene, row, clip, start, end, flicksToSeconds(clip.source_in), width);
      if (dimmed) ctx.globalAlpha = 1;
      // Tout juste posé : un contour d'accent qui s'efface (retour après le dépôt).
      const landed = scene.landed;
      // Clip visé par un effet glissé (0.5) : contour d'accent tant que le pointeur est dessus.
      if (scene.overlay.effectTarget === clip.id) {
        ctx.strokeStyle = p.accent;
        ctx.lineWidth = 2;
        roundRect(
          ctx,
          timeToX(start, view) - 1,
          y - 1,
          timeToX(end, view) - timeToX(start, view) + 2,
          row.height + 1,
          CLIP_RADIUS + 1,
        );
        ctx.stroke();
        ctx.lineWidth = 1;
      }
      if (landed && landed.progress < 1 && landed.isLanded(clip.id)) {
        const x0 = timeToX(start, view);
        const x1 = timeToX(end, view);
        ctx.globalAlpha = 1 - landed.progress;
        ctx.strokeStyle = p.accent;
        ctx.lineWidth = 2;
        roundRect(ctx, x0 - 1, y - 1, x1 - x0 + 2, row.height + 1, CLIP_RADIUS + 1);
        ctx.stroke();
        ctx.lineWidth = 1;
        ctx.globalAlpha = 1;
      }
    }
    drawTransitions(ctx, scene, row, width);
    drawRowMarkers(ctx, scene, row, y, width);
    drawLanes(ctx, scene, row, width);
    if (row.track.locked) lockedHatch(ctx, p, y, width, row.height - 1);
  }
  // Pendant un glisser : la piste visée se teinte, chaque fantôme est cerné d'accent et un
  // trait marque son début (là où le clip va tomber).
  const ghostRows = new Set(scene.overlay.ghosts.map((g) => g.row));
  for (const row of ghostRows) {
    const y = RULER_HEIGHT + row.top - view.scrollY;
    ctx.fillStyle = p.accent;
    ctx.globalAlpha = 0.07;
    ctx.fillRect(0, y, width, row.height - 1);
    ctx.globalAlpha = 1;
  }
  for (const ghost of scene.overlay.ghosts) {
    const gy = RULER_HEIGHT + ghost.row.top - view.scrollY;
    const gx0 = timeToX(ghost.start, view);
    const gx1 = timeToX(ghost.end, view);
    ctx.globalAlpha = 0.85;
    drawClip(
      ctx,
      scene,
      ghost.row,
      ghost.clip,
      ghost.start,
      ghost.end,
      ghost.sourceIn,
      width,
      true,
    );
    ctx.globalAlpha = 1;
    // Les marqueurs du clip voyagent avec son fantôme (décalés du rognage du début).
    if (scene.sequence) {
      const shift =
        clipStart(ghost.clip) -
        ghost.start +
        (ghost.sourceIn - flicksToSeconds(ghost.clip.source_in));
      for (const marker of scene.sequence.markers) {
        if (markerClip(marker) !== ghost.clip.id) continue;
        const t = flicksToSeconds(marker.time) - shift;
        if (t >= ghost.start && t <= ghost.end) {
          const limit = timeToX(ghost.end, view);
          drawClipMarker(ctx, scene, marker, timeToX(t, view), gy, ghost.row.height, limit);
        }
      }
    }
    ctx.strokeStyle = p.accent;
    ctx.lineWidth = 2;
    roundRect(ctx, gx0, gy + 1, gx1 - gx0, ghost.row.height - 3, CLIP_RADIUS);
    ctx.stroke();
    ctx.lineWidth = 1;
    ctx.fillStyle = p.accent;
    ctx.fillRect(Math.round(gx0) - 1, gy, 2, ghost.row.height - 1);
  }
  // Marqueurs de la règle : un filet très discret à travers les pistes (plus net sélectionné).
  if (scene.sequence) {
    ctx.strokeStyle = p.marker;
    for (const marker of scene.sequence.markers) {
      if (markerAnchor(marker).kind !== "sequence") continue;
      const x = Math.round(timeToX(markerTime(marker, scene), view)) + 0.5;
      if (x < 0 || x > width) continue;
      ctx.globalAlpha = marker.id === scene.selectedMarker ? 0.45 : 0.18;
      ctx.beginPath();
      ctx.moveTo(x, RULER_HEIGHT);
      ctx.lineTo(x, height);
      ctx.stroke();
    }
    ctx.globalAlpha = 1;
  }
  ctx.restore();

  drawRuler(ctx, width, scene);

  // Proposition de l'IA : zones retirées hachurées (bobine-900 à 60 % + bord accent).
  if (scene.proposal) {
    ctx.save();
    ctx.beginPath();
    ctx.rect(0, RULER_HEIGHT, width, height - RULER_HEIGHT);
    ctx.clip();
    for (const cut of scene.proposal.cuts) {
      const x0 = timeToX(cut.start, view);
      const x1 = timeToX(cut.end, view);
      if (x1 < 0 || x0 > width) continue;
      // Même zone que dans la bande (Scène, 0.6.1) : rayures à 135°, bord tireté de 1,5 px.
      proposalZone(ctx, x0, RULER_HEIGHT + 2, Math.max(4, x1 - x0), height - RULER_HEIGHT - 4, p);
    }
    // Clips prévus (ajoutés ou déplacés) : hachures bleues à leur place, sur leur piste.
    for (const planned of scene.proposal.planned ?? []) {
      const row = scene.rows.find((r) => r.track.id === planned.trackId);
      if (!row) continue;
      const x0 = timeToX(planned.start, view);
      const x1 = timeToX(planned.end, view);
      if (x1 < 0 || x0 > width) continue;
      const y = RULER_HEIGHT + row.top - view.scrollY + 2;
      const w = Math.max(2, x1 - x0);
      const h = row.height - 5;
      ctx.globalAlpha = 0.18;
      ctx.fillStyle = p.info;
      roundRect(ctx, x0, y, w, h, CLIP_RADIUS);
      ctx.fill();
      ctx.globalAlpha = 0.6;
      ctx.strokeStyle = p.info;
      hatch(ctx, x0, y, w, h, 6);
      ctx.globalAlpha = 1;
      ctx.setLineDash([4, 3]);
      ctx.lineWidth = 1.5;
      roundRect(ctx, x0 + 0.75, y + 0.75, w - 1.5, h - 1.5, CLIP_RADIUS);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.lineWidth = 1;
    }
    // Coupes prévues : un trait pointillé sur la piste du clip scindé.
    for (const split of scene.proposal.splits ?? []) {
      const row = scene.rows.find((r) => r.track.id === split.trackId);
      if (!row) continue;
      const x = Math.round(timeToX(split.at, view)) + 0.5;
      if (x < 0 || x > width) continue;
      const y = RULER_HEIGHT + row.top - view.scrollY;
      ctx.strokeStyle = p.info;
      ctx.lineWidth = 2;
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      ctx.moveTo(x, y);
      ctx.lineTo(x, y + row.height - 1);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.lineWidth = 1;
    }
    ctx.restore();
  }

  // Repères d'outil.
  const vline = (seconds: number, color: string, dashed: boolean) => {
    const x = Math.round(timeToX(seconds, view)) + 0.5;
    ctx.save();
    ctx.strokeStyle = color;
    if (dashed) ctx.setLineDash([3, 3]);
    ctx.beginPath();
    ctx.moveTo(x, RULER_HEIGHT);
    ctx.lineTo(x, height);
    ctx.stroke();
    ctx.restore();
  };
  // Ligne d'accroche fine (V0) : 1 px plein, couleur d'accent, pendant le magnétisme.
  if (scene.overlay.snapAt != null) {
    vline(scene.overlay.snapAt, p.accent, false);
    // Accroche : un petit losange au pied de la règle, là où le clip s'est collé.
    const sx = Math.round(timeToX(scene.overlay.snapAt, view)) + 0.5;
    ctx.fillStyle = p.accent;
    ctx.beginPath();
    ctx.moveTo(sx, RULER_HEIGHT - 4);
    ctx.lineTo(sx + 4, RULER_HEIGHT);
    ctx.lineTo(sx, RULER_HEIGHT + 4);
    ctx.lineTo(sx - 4, RULER_HEIGHT);
    ctx.closePath();
    ctx.fill();
  }
  if (scene.overlay.bladeAt != null) vline(scene.overlay.bladeAt, p.fg, false);
  // Coupe visée par une transition glissée (V4) : la coupe s'allume sur sa piste.
  const target = scene.overlay.transitionTarget;
  const targetRow = target ? scene.rows.find((r) => r.track.id === target.trackId) : null;
  if (target && targetRow) {
    const x = Math.round(timeToX(target.at, view));
    const y = RULER_HEIGHT + targetRow.top - view.scrollY;
    ctx.fillStyle = p.accent;
    roundRect(ctx, x - 3, y + 1, 6, targetRow.height - 3, 3);
    ctx.fill();
  }

  // Étiquette du dépôt : dit ce qui va se passer avant le relâchement.
  const firstGhost = scene.overlay.ghosts[0];
  if (scene.overlay.label && firstGhost) {
    ctx.font = "600 11px Satoshi, sans-serif";
    ctx.textBaseline = "middle";
    const text = scene.overlay.label;
    const w = ctx.measureText(text).width + 12;
    // Refus : étiquette rouge et petit « non » de la tête (secousse amortie).
    const refused = scene.overlay.refusedAt;
    const shake = refused == null ? 0 : refuseOffset(performance.now() - refused);
    const x = Math.max(4, Math.min(width - w - 4, timeToX(firstGhost.start, view))) + shake;
    const y = Math.max(RULER_HEIGHT + 2, RULER_HEIGHT + firstGhost.row.top - view.scrollY - 20);
    ctx.fillStyle = refused == null ? p.accent : p.danger;
    roundRect(ctx, x, y, w, 18, 4);
    ctx.fill();
    ctx.fillStyle = p.onAccent;
    ctx.fillText(text, x + 6, y + 9);
    // Indice des modificateurs, discret, juste au-dessus de l'étiquette.
    const hint = scene.overlay.hint;
    if (hint) {
      ctx.font = "500 10px Satoshi, sans-serif";
      const hw = ctx.measureText(hint).width + 10;
      const hx = Math.max(4, Math.min(width - hw - 4, x));
      const hy = y - 17 >= RULER_HEIGHT ? y - 17 : y + 20;
      ctx.fillStyle = p.surface;
      roundRect(ctx, hx, hy, hw, 15, 4);
      ctx.fill();
      ctx.fillStyle = p.fgMuted;
      ctx.fillText(hint, hx + 5, hy + 7.5);
    }
  }

  // Insertion : un trait d'accent épais sur la piste, avec deux crans, là où la suite recule.
  const insert = scene.overlay.insertAt;
  if (insert) {
    const x = Math.round(timeToX(insert.at, view));
    const y = RULER_HEIGHT + insert.row.top - view.scrollY;
    ctx.fillStyle = p.accent;
    ctx.fillRect(x - 1, y - 2, 3, insert.row.height + 3);
    ctx.beginPath();
    ctx.moveTo(x - 5, y - 4);
    ctx.lineTo(x + 6, y - 4);
    ctx.lineTo(x + 0.5, y + 2);
    ctx.closePath();
    ctx.moveTo(x - 5, y + insert.row.height + 3);
    ctx.lineTo(x + 6, y + insert.row.height + 3);
    ctx.lineTo(x + 0.5, y + insert.row.height - 3);
    ctx.closePath();
    ctx.fill();
  }

  // Dépôt qui crée une piste : une rangée fantôme en pointillés (audit P2-1).
  const newTrack = scene.overlay.newTrack;
  if (newTrack) {
    const last = scene.rows[scene.rows.length - 1];
    const top = newTrack.above
      ? RULER_HEIGHT - view.scrollY - 4
      : RULER_HEIGHT + (last ? last.top + rowSpan(last) : 0) - view.scrollY;
    const y = Math.max(RULER_HEIGHT, top);
    ctx.save();
    ctx.fillStyle = p.accent;
    ctx.globalAlpha = 0.08;
    ctx.fillRect(0, y, width, 22);
    ctx.globalAlpha = 0.7;
    ctx.strokeStyle = p.accent;
    ctx.setLineDash([4, 3]);
    ctx.strokeRect(0.5, y + 0.5, width - 1, 21);
    ctx.restore();
    ctx.font = "500 10px Satoshi, sans-serif";
    ctx.textBaseline = "middle";
    ctx.fillStyle = p.accent;
    ctx.fillText(i18n.t(`timeline.newTrack.${newTrack.kind}`), 8, y + 11);
  }

  // Coupe survolée : deux crochets qui disent « glisser ici roule la coupe » (audit P2-3).
  const cut = scene.overlay.hoverCut;
  const cutRow = cut ? scene.rows.find((r) => r.track.id === cut.trackId) : null;
  if (cut && cutRow) {
    const x = Math.round(timeToX(cut.at, view));
    const y = RULER_HEIGHT + cutRow.top - view.scrollY;
    ctx.fillStyle = p.accent;
    ctx.fillRect(x - 1, y + 1, 2, cutRow.height - 3);
    ctx.fillRect(x - 5, y + 1, 4, 2);
    ctx.fillRect(x + 1, y + 1, 4, 2);
    ctx.fillRect(x - 5, y + cutRow.height - 4, 4, 2);
    ctx.fillRect(x + 1, y + cutRow.height - 4, 4, 2);
  }

  // Infobulle d'un fondu ou d'un volume en cours de réglage (V4).
  const tip = scene.overlay.fade?.label ?? scene.overlay.volume?.label ?? null;
  const tipClip = scene.overlay.fade?.clipId ?? scene.overlay.volume?.clipId ?? null;
  if (tip && tipClip) {
    const row = scene.rows.find((r) => r.track.clips.some((c) => c.id === tipClip));
    const clip = row?.track.clips.find((c) => c.id === tipClip);
    if (row && clip) {
      ctx.font = "600 11px Satoshi, sans-serif";
      ctx.textBaseline = "middle";
      const w = ctx.measureText(tip).width + 12;
      const cx = timeToX(flicksToSeconds(clip.timeline_start), view);
      const x = Math.max(4, Math.min(width - w - 4, cx));
      const y = Math.max(RULER_HEIGHT + 2, RULER_HEIGHT + row.top - view.scrollY - 20);
      ctx.fillStyle = p.surface;
      roundRect(ctx, x, y, w, 18, 4);
      ctx.fill();
      ctx.fillStyle = p.fg;
      ctx.fillText(tip, x + 6, y + 9);
    }
  }

  // Infobulle d'une transition dont on glisse un bord (US-3.8), centrée au-dessus d'elle.
  const tr = scene.overlay.transitionDrag;
  const trRow = tr
    ? scene.rows.find((r) => (r.track.transitions ?? []).some((x) => x.id === tr.id))
    : null;
  const trCut = tr && trRow ? trRow.track.transitions?.find((x) => x.id === tr.id) : null;
  const trSpan = trCut && trRow ? transitionSpan(trRow.track, trCut) : null;
  if (tr && trRow && trSpan) {
    ctx.font = "600 11px Satoshi, sans-serif";
    ctx.textBaseline = "middle";
    const w = ctx.measureText(tr.label).width + 12;
    const cx = timeToX(trSpan.cut, view);
    const x = Math.max(4, Math.min(width - w - 4, cx - w / 2));
    const y = Math.max(RULER_HEIGHT + 2, RULER_HEIGHT + trRow.top - view.scrollY - 20);
    ctx.fillStyle = p.surface;
    roundRect(ctx, x, y, w, 18, 4);
    ctx.fill();
    ctx.fillStyle = p.fg;
    ctx.fillText(tr.label, x + 6, y + 9);
  }

  // Infobulle libre (V5 : décalage ou étirement de keyframes).
  const free = scene.overlay.tip;
  if (free) {
    ctx.font = "600 11px Satoshi, sans-serif";
    ctx.textBaseline = "middle";
    const w = ctx.measureText(free.text).width + 12;
    const x = Math.max(4, Math.min(width - w - 4, free.x + 10));
    const y = Math.max(RULER_HEIGHT + 2, free.y - 24);
    ctx.fillStyle = p.surface;
    roundRect(ctx, x, y, w, 18, 4);
    ctx.fill();
    ctx.fillStyle = p.fg;
    ctx.fillText(free.text, x + 6, y + 9);
  }

  const m = scene.overlay.marquee;
  if (m) {
    const x = Math.min(m.x0, m.x1);
    const y = Math.min(m.y0, m.y1);
    ctx.fillStyle = p.accent;
    ctx.globalAlpha = 0.08;
    ctx.fillRect(x, y, Math.abs(m.x1 - m.x0), Math.abs(m.y1 - m.y0));
    ctx.globalAlpha = 1;
    ctx.strokeStyle = p.accent;
    ctx.strokeRect(x + 0.5, y + 0.5, Math.abs(m.x1 - m.x0), Math.abs(m.y1 - m.y0));
  }
}

/**
 * Tête de lecture : rouge, pleine hauteur. Dessinée sur son propre canvas, au-dessus de celui
 * des clips : pendant la lecture, elle seule bouge à chaque image (audit timeline-6).
 */
export function drawPlayhead(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  seconds: number,
  view: View,
  p: Palette,
): void {
  ctx.clearRect(0, 0, width, height);
  const px = Math.round(timeToX(seconds, view)) + 0.5;
  if (px < -8 || px > width + 8) return;
  ctx.strokeStyle = p.accent;
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(px, RULER_HEIGHT - 6);
  ctx.lineTo(px, height);
  ctx.stroke();
  ctx.fillStyle = p.accent;
  ctx.beginPath();
  ctx.moveTo(px - 6, 4);
  ctx.lineTo(px + 6, 4);
  ctx.lineTo(px + 6, RULER_HEIGHT - 12);
  ctx.lineTo(px, RULER_HEIGHT - 6);
  ctx.lineTo(px - 6, RULER_HEIGHT - 12);
  ctx.closePath();
  ctx.fill();
}

/** Piste verrouillée : voile du fond puis hachures diagonales, lisibles dans les deux thèmes. */
function lockedHatch(
  ctx: CanvasRenderingContext2D,
  p: Palette,
  y: number,
  width: number,
  h: number,
): void {
  ctx.save();
  ctx.beginPath();
  ctx.rect(0, y, width, h);
  ctx.clip();
  ctx.globalAlpha = 0.35;
  ctx.fillStyle = p.bg;
  ctx.fillRect(0, y, width, h);
  ctx.globalAlpha = 0.18;
  ctx.strokeStyle = p.fgMuted;
  ctx.lineWidth = 1;
  ctx.beginPath();
  for (let hx = -h; hx < width; hx += 8) {
    ctx.moveTo(hx, y + h);
    ctx.lineTo(hx + h, y);
  }
  ctx.stroke();
  ctx.restore();
}

function markerTime(marker: Marker, scene: Scene): number {
  const drag = scene.overlay.markerDrag;
  return drag && drag.id === marker.id ? drag.time : flicksToSeconds(marker.time);
}

/**
 * Marqueurs des clips d'une piste : ils suivent le clip affiché (glissement des silences compris).
 * Une pastille en bas du clip (`drawClipMarker`).
 */
function drawRowMarkers(
  ctx: CanvasRenderingContext2D,
  scene: Scene,
  row: Row,
  y: number,
  width: number,
): void {
  if (!scene.sequence) return;
  for (const marker of scene.sequence.markers) {
    const id = markerClip(marker);
    const clip = id ? row.track.clips.find((c) => c.id === id) : undefined;
    if (!clip || scene.overlay.dimmed.has(clip.id)) continue;
    const start = shownStart(scene, clip, row.track.id);
    const end = start + flicksToSeconds(clip.duration);
    // Glissé, le marqueur reste dans son clip (le core le ramène au bord, comme ici).
    const t = Math.min(end, Math.max(start, start + markerTime(marker, scene) - clipStart(clip)));
    const x = timeToX(t, scene.view);
    if (x < -40 || x > width + 4) continue;
    drawClipMarker(ctx, scene, marker, x, y, row.height, timeToX(end, scene.view));
  }
}

/** Rayon de la pastille d'un marqueur (repère de changement de bobine, comme sur la pellicule). */
const CUE_RADIUS = 3.5;

/** Pastille de repère : disque couleur marqueur cerclé de sombre (lisible sur toutes les images). */
function cueDot(
  ctx: CanvasRenderingContext2D,
  p: Palette,
  x: number,
  y: number,
  selected: boolean,
) {
  ctx.beginPath();
  ctx.arc(x, y, CUE_RADIUS + 1.5, 0, Math.PI * 2);
  ctx.fillStyle = selected ? p.fg : p.bg;
  ctx.fill();
  ctx.beginPath();
  ctx.arc(x, y, CUE_RADIUS, 0, Math.PI * 2);
  ctx.fillStyle = p.marker;
  ctx.fill();
}

/**
 * Marqueur de clip : une pastille en bas du clip, sans trait. Sélectionné, un filet relie la
 * pastille au haut du clip et son nom s'affiche en étiquette sombre, jusqu'au bord `limitX`.
 */
function drawClipMarker(
  ctx: CanvasRenderingContext2D,
  scene: Scene,
  marker: Marker,
  rawX: number,
  y: number,
  height: number,
  limitX: number,
): void {
  const p = scene.palette;
  const x = Math.round(rawX) + 0.5;
  const cy = y + height - CUE_INSET;
  const selected = marker.id === scene.selectedMarker;
  if (selected) {
    ctx.fillStyle = p.fg;
    ctx.globalAlpha = 0.5;
    ctx.fillRect(x - 0.5, y + 2, 1, cy - y - 2);
    ctx.globalAlpha = 1;
  }
  cueDot(ctx, p, x, cy, selected);
  if (!selected || !marker.label) return;
  ctx.font = BADGE_FONT;
  ctx.textBaseline = "middle";
  const left = x + CUE_RADIUS + 5;
  const text = fitLabel(ctx, marker.label, limitX - left - 10);
  if (!text) return;
  const w = measure(ctx, BADGE_FONT, text) + 10;
  ctx.fillStyle = p.labelBand;
  roundRect(ctx, left, cy - BADGE_HEIGHT / 2, w, BADGE_HEIGHT, BADGE_HEIGHT / 2);
  ctx.fill();
  ctx.fillStyle = p.clipLabel;
  ctx.fillText(text, left + 5, cy + 0.5);
}

function drawRuler(ctx: CanvasRenderingContext2D, width: number, scene: Scene): void {
  const { palette: p, view } = scene;
  ctx.fillStyle = p.surface;
  ctx.fillRect(0, 0, width, RULER_HEIGHT);
  ctx.fillStyle = p.border;
  ctx.fillRect(0, RULER_HEIGHT - 1, width, 1);

  // Plage d'entrée / sortie (I / O) : bande claire sur la règle, crochets aux bornes.
  const { in: inPoint, out: outPoint } = scene.inOut;
  if (inPoint != null || outPoint != null) {
    const x0 = timeToX(inPoint ?? 0, view);
    const x1 = outPoint != null ? timeToX(outPoint, view) : width;
    ctx.fillStyle = p.hover;
    ctx.fillRect(
      Math.max(0, x0),
      0,
      Math.max(0, Math.min(width, x1) - Math.max(0, x0)),
      RULER_HEIGHT - 1,
    );
    ctx.fillStyle = p.fg;
    if (inPoint != null) {
      ctx.fillRect(Math.round(x0), 2, 2, RULER_HEIGHT - 4);
      ctx.fillRect(Math.round(x0), 2, 6, 2);
    }
    if (outPoint != null) {
      ctx.fillRect(Math.round(x1) - 2, 2, 2, RULER_HEIGHT - 4);
      ctx.fillRect(Math.round(x1) - 6, 2, 6, 2);
    }
  }

  const step = rulerStep(view.pxPerSecond, frameSeconds(scene.fps));
  const minor = step / 5;
  const first = Math.floor(view.scrollX / minor) * minor;
  ctx.font = "11px Satoshi, sans-serif";
  ctx.textBaseline = "top";
  for (let t = first; timeToX(t, view) < width; t += minor) {
    const x = Math.round(timeToX(t, view)) + 0.5;
    if (x < 0) continue;
    const major = Math.abs(t / step - Math.round(t / step)) < 1e-6;
    ctx.fillStyle = major ? p.fgMuted : p.borderStrong;
    ctx.fillRect(x - 0.5, major ? RULER_HEIGHT - 10 : RULER_HEIGHT - 5, 1, major ? 9 : 4);
    if (major) {
      ctx.fillStyle = p.fgMuted;
      ctx.fillText(formatTimecode(Math.max(0, t), scene.fps), x + 4, 4);
    }
  }

  // Marqueurs (ambre, pour ne pas les confondre avec la tête de lecture).
  if (!scene.sequence) return;
  for (const marker of scene.sequence.markers) {
    if (markerAnchor(marker).kind !== "sequence") continue;
    const t = markerTime(marker, scene);
    const x = Math.round(timeToX(t, view));
    const selected = marker.id === scene.selectedMarker;
    if (marker.duration > 0) {
      const w = flicksToSeconds(marker.duration) * view.pxPerSecond;
      ctx.fillStyle = p.marker;
      ctx.globalAlpha = 0.35;
      ctx.fillRect(x, RULER_HEIGHT - 6, w, 5);
      ctx.globalAlpha = 1;
    }
    if (x < -40 || x > width + 4) continue;
    // Même pastille que sur les clips ; le nom en gris sur le fond de la règle, pas en couleur.
    const cy = RULER_HEIGHT - CUE_INSET;
    cueDot(ctx, p, x + 0.5, cy, selected);
    if (marker.label) {
      ctx.font = BADGE_FONT;
      ctx.textBaseline = "middle";
      const w = measure(ctx, BADGE_FONT, marker.label);
      ctx.fillStyle = p.surface;
      ctx.fillRect(x + CUE_RADIUS + 3, cy - 6, w + 6, 12);
      ctx.fillStyle = selected ? p.fg : p.fgMuted;
      ctx.fillText(marker.label, x + CUE_RADIUS + 6, cy + 0.5);
    }
  }
}

function roundRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
) {
  ctx.beginPath();
  roundRectPath(ctx, x, y, w, h, r);
}

/** Hachures obliques limitées à un rectangle (trait et opacité posés par l'appelant). */
function hatch(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  step: number,
): void {
  ctx.save();
  ctx.beginPath();
  ctx.rect(x, y, w, h);
  ctx.clip();
  ctx.beginPath();
  for (let hx = x - h; hx < x + w; hx += step) {
    ctx.moveTo(hx, y + h);
    ctx.lineTo(hx + h, y);
  }
  ctx.stroke();
  ctx.restore();
}

/** Couleur d'un clip selon son contenu (DA : la couleur est au contenu, lot 0). */
export function clipColor(
  p: Palette,
  trackKind: Row["track"]["kind"],
  clip: Clip,
  role?: Row["track"]["role"],
): string {
  if (trackKind === "audio") return p.clipAudio;
  // Objet nul (0.5) : invisible à l'image, donc sans couleur de contenu (hachures, `drawClip`).
  if (clip.source.type === "null") return p.surface;
  // Calque d'effets (0.6-F) : sans image non plus, rayé à l'horizontale (`drawClip`).
  if (clip.source.type === "adjustment") return p.surface;
  // Groupe (0.6-G) : pas d'image à lui non plus, pointillés (`drawClip`).
  if (clip.source.type === "group") return p.surface;
  // Caméra (0.6-C) : sans image, rayée à la verticale (`drawClip`).
  if (clip.source.type === "camera") return p.surface;
  // Sous-titres (0.6.3) : jaune, la couleur de leur piste.
  if (clip.source.type === "text" && role === "captions") return p.clipCaption;
  if (clip.source.type !== "media") return p.clipGraphic;
  return p.clipVideo;
}

function drawClip(
  ctx: CanvasRenderingContext2D,
  scene: Scene,
  row: Row,
  clip: Clip,
  start: number,
  end: number,
  sourceIn: number,
  width: number,
  ghost = false,
): void {
  const { view, palette: p } = scene;
  const x = timeToX(start, view);
  const w = Math.max(1, (end - start) * view.pxPerSecond);
  if (x > width || x + w < 0) return;
  const y = RULER_HEIGHT + row.top - view.scrollY + 2;
  const h = row.height - 5;
  const mediaId = mediaOf(clip);
  const media = mediaId ? scene.media.get(mediaId) : undefined;
  const isAudio = row.track.kind === "audio";
  // Texte ou forme (V3) : pas de vignette, son contenu en étiquette.
  const graphic = mediaId ? null : (scene.graphicLabel?.(clip) ?? "");
  const selected = scene.selected.has(clip.id);
  // Instant du média à `local` secondes du début (vitesse, rampe, sens : V4), décalé comme
  // le fantôme d'un slip (`sourceIn`).
  const retimed = isRetimed(clip);
  const slip = sourceIn - flicksToSeconds(clip.source_in);
  const mediaAt = (local: number) =>
    retimed ? sourceTimeAt(clip, local) + slip : sourceIn + local;

  // Petite piste : le nom seul ; moyenne : le contenu ; grande : keyframes et courbes.
  const detail = clipDetail(row.height);
  const color = clipColor(p, row.track.kind, clip, row.track.role);

  ctx.save();
  if (!clip.enabled) ctx.globalAlpha *= 0.4;
  roundRect(ctx, x, y, w, h, CLIP_RADIUS);
  ctx.fillStyle = color;
  ctx.fill();
  ctx.clip();
  if (clip.source.type === "null") {
    ctx.save();
    ctx.globalAlpha *= 0.5;
    ctx.strokeStyle = p.fgSubtle;
    hatch(ctx, x, y, w, h, 8);
    ctx.restore();
  }
  if (clip.source.type === "camera") {
    // Fines lignes verticales : le nul est rayé en biais, le calque d'effets à l'horizontale.
    ctx.save();
    ctx.globalAlpha *= 0.4;
    ctx.strokeStyle = p.fgSubtle;
    ctx.lineWidth = 1;
    ctx.beginPath();
    // Rayures attachées au clip (elles défilent avec lui), dessinées sur la partie visible.
    const first = x + 3.5 + Math.max(0, Math.ceil((-x - 3.5) / 5)) * 5;
    for (let lx = first; lx < Math.min(x + w, width); lx += 5) {
      ctx.moveTo(lx, y);
      ctx.lineTo(lx, y + h);
    }
    ctx.stroke();
    ctx.restore();
  }
  if (clip.source.type === "adjustment") {
    // Fines lignes horizontales : une couche posée sur les pistes du dessous.
    ctx.save();
    ctx.globalAlpha *= 0.4;
    ctx.strokeStyle = p.fgSubtle;
    ctx.lineWidth = 1;
    ctx.beginPath();
    const from = Math.max(x, 0);
    const to = Math.min(x + w, width);
    for (let ly = y + 3.5; ly < y + h; ly += 4) {
      ctx.moveTo(from, ly);
      ctx.lineTo(to, ly);
    }
    ctx.stroke();
    ctx.restore();
  }
  if (clip.source.type === "group" && row.minis && !ghost) {
    drawMiniBars(ctx, scene, row, clip);
  } else if (clip.source.type === "group") {
    // Groupe (0.6-G) : deux traits comme une pile de calques, sur le bord gauche.
    ctx.save();
    ctx.globalAlpha *= 0.5;
    ctx.strokeStyle = p.fgSubtle;
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (const dy of [h * 0.35, h * 0.55]) {
      ctx.moveTo(x + 6, y + dy + 0.5);
      ctx.lineTo(x + 14, y + dy + 0.5);
    }
    ctx.stroke();
    ctx.restore();
  }

  // Contenu : vignettes (vidéo) ou waveform (audio).
  const visibleStart = Math.max(x, 0);
  const visibleEnd = Math.min(x + w, width);
  if (detail !== "name" && !isAudio && mediaId && media && media.kind !== "audio") {
    drawThumbnails(
      ctx,
      mediaId,
      media.kind === "image",
      x,
      y,
      w,
      h,
      mediaAt,
      end - start,
      view,
      visibleStart,
      visibleEnd,
      p.fg,
    );
  } else if (detail !== "name" && isAudio && mediaId) {
    // Niveau de détail adapté au zoom : quelques seaux par pixel, jamais toute la waveform.
    const peaks = waveform(mediaId, clip.audio_stream ?? 0, view.pxPerSecond);
    // Pas encore calculée : un squelette (bande plate), jamais de spinner (moment n° 4, V0).
    if (!peaks) skeleton(ctx, visibleStart, y + h / 2 + 2, visibleEnd - visibleStart, 8, p.fg);
    if (peaks) {
      const mid = y + h / 2 + 6;
      const amp = (h - 14) / 2;
      // Une forme pleine (contour du haut, puis du bas à rebours) plutôt qu'une barre par pixel :
      // zoomé au-delà d'un seau par pixel, les seaux sont interpolés, sans marches d'escalier.
      const pick = (index: number, side: 0 | 1) => peaks.peaks[index * 2 + side] ?? 0;
      const tops: number[] = [];
      const bottoms: number[] = [];
      const first = Math.floor(visibleStart);
      for (let px = first; px <= Math.ceil(visibleEnd); px++) {
        const local = (px - x) / view.pxPerSecond;
        const fa = mediaAt(local) * peaks.bucketsPerSecond;
        const fb = mediaAt(local + 1 / view.pxPerSecond) * peaks.bucketsPerSecond;
        let lo = 0;
        let hi = 0;
        if (Math.abs(fb - fa) < 1) {
          // Moins d'un seau dans la colonne : valeur lue entre les centres des deux seaux voisins.
          const f = (fa + fb) / 2 - 0.5;
          const i = Math.floor(f);
          const k = f - i;
          lo = pick(i, 0) * (1 - k) + pick(i + 1, 0) * k;
          hi = pick(i, 1) * (1 - k) + pick(i + 1, 1) * k;
        } else {
          const b0 = Math.floor(Math.min(fa, fb));
          const b1 = Math.floor(Math.max(fa, fb));
          for (let b = b0; b < b1; b++) {
            lo = Math.min(lo, pick(b, 0));
            hi = Math.max(hi, pick(b, 1));
          }
        }
        // Un trait d'un demi-pixel de part et d'autre reste visible sur le silence.
        tops.push(Math.min(mid - 0.5, mid - (hi / 127) * amp));
        bottoms.push(Math.max(mid + 0.5, mid - (lo / 127) * amp));
      }
      ctx.beginPath();
      ctx.moveTo(first, tops[0] ?? mid);
      for (let i = 1; i < tops.length; i++) ctx.lineTo(first + i, tops[i] ?? mid);
      for (let i = bottoms.length - 1; i >= 0; i--) ctx.lineTo(first + i, bottoms[i] ?? mid);
      ctx.closePath();
      ctx.fillStyle = p.waveform;
      ctx.fill();
    }
  }

  if (mediaId)
    drawCompositionCache(ctx, scene, clip, x, y + h, w, sourceIn, visibleStart, visibleEnd);

  // Badges monochromes en bas à droite (vitesse, effets) ; sur une piste basse, ils partagent
  // la rangée du nom, qui leur laisse la place.
  const badgesWidth = w > 40 ? drawBadges(ctx, p, clip, x, y, w, h, visibleEnd) : 0;
  if (!ghost) drawGroupIcon(ctx, scene, row, clip);

  // Nom du média sans extension sur un dégradé sombre en haut du clip (ambiance du
  // 2026-11-24, plus de bandeau noir) : lisible sur n'importe quelle vignette.
  const raw = media?.name ?? graphic;
  const repeated = isAudio && linkedToVideo(scene.rows, clip);
  // Calque seul d'un SVG (0.6-D) : son numéro après le nom du fichier.
  const layer = clip.props.svg_layer;
  const named = media ? withoutExtension(raw ?? "") : raw;
  const label = repeated
    ? null
    : layer != null
      ? `${named} · ${i18n.t("svgLayers.layer", { index: layer + 1 })}`
      : named;
  if (w > 24 && label) {
    const textX = Math.max(x, 0) + LABEL_PAD;
    const reserved = h < 40 && badgesWidth > 0 ? badgesWidth + 6 : 0;
    // Clip animé : le chevron des keyframes occupe le coin en haut à droite.
    const chevron =
      detail !== "name" && w >= CHEVRON_MIN_WIDTH && animatedProps(clip).length > 0
        ? CHEVRON_SIZE + 4
        : 0;
    const end = Math.min(visibleEnd, x + w - chevron);
    const available = end - textX - LABEL_PAD - reserved;
    ctx.font = LABEL_FONT;
    const text = fitLabel(ctx, label, available);
    if (text) {
      ctx.save();
      ctx.translate(0, y);
      ctx.fillStyle = labelGradient(ctx, p.labelBand);
      ctx.fillRect(visibleStart, 0, visibleEnd - visibleStart, LABEL_GRADIENT_HEIGHT);
      ctx.restore();
      ctx.fillStyle = p.clipLabel;
      ctx.textBaseline = "middle";
      ctx.fillText(text, textX, y + 11);
    }
  }

  drawFadesAndLines(ctx, scene, row, clip, x, y, w, h, end - start, detail);

  drawKeySummary(ctx, scene, clip, x, y, w, h, selected, detail);
  ctx.restore();

  // Bordure : sélectionné = trait blanc et halo de la couleur du type (refonte, lot 3) ;
  // fantôme = accent ; sinon trait clair.
  ctx.save();
  if (selected && !ghost) {
    ctx.strokeStyle = color;
    ctx.globalAlpha = 0.55;
    ctx.lineWidth = 3;
    roundRect(ctx, x - 1.5, y - 1.5, w + 3, h + 3, CLIP_RADIUS + 1.5);
    ctx.stroke();
    ctx.globalAlpha = 1;
  }
  roundRect(ctx, x + 0.75, y + 0.75, w - 1.5, h - 1.5, CLIP_RADIUS);
  if (selected && !ghost) {
    ctx.strokeStyle = p.clipLabel;
    ctx.lineWidth = 1.5;
  } else if (ghost) {
    ctx.strokeStyle = p.accent;
    ctx.lineWidth = 1.5;
  } else {
    ctx.strokeStyle = p.clipEdge;
    ctx.lineWidth = 1;
  }
  ctx.stroke();
  // Enfant d'un groupe sélectionné (0.6-G) : contour pointillé d'accent, on voit ce qu'il range.
  if (!selected && !ghost && inSelectedGroup(scene, clip)) {
    ctx.save();
    ctx.setLineDash([3, 3]);
    ctx.strokeStyle = p.accent;
    ctx.lineWidth = 1.5;
    ctx.stroke();
    ctx.restore();
  }
  // Clip ajouté ou modifié par une proposition de l'IA : bleu à 25 % (knowledge/11).
  if (scene.proposal?.changed.has(clip.id)) {
    ctx.globalAlpha = 0.25;
    ctx.fillStyle = p.info;
    ctx.fill();
    ctx.globalAlpha = 1;
    ctx.strokeStyle = p.info;
    ctx.lineWidth = 1.5;
    ctx.stroke();
  }
  const edge = scene.overlay.hoverEdge;
  if (edge && edge.clipId === clip.id) {
    // Poignée de trim au survol (V0) : barre pleine de 4 px, du côté du bord pris.
    ctx.fillStyle = p.accent;
    ctx.fillRect(edge.zone === "start" ? x : x + w - 4, y, 4, h);
  }
  ctx.restore();
}

/**
 * Composition HyperFrames (0.9) : trait en bas du clip. Plein = rendu en cache ; par morceaux = images
 * de l'aperçu en direct prêtes (une sur huit d'abord, puis il se remplit). Rien sans composition.
 */
function drawCompositionCache(
  ctx: CanvasRenderingContext2D,
  scene: Scene,
  clip: Clip,
  x: number,
  bottom: number,
  w: number,
  sourceIn: number,
  visibleStart: number,
  visibleEnd: number,
): void {
  const cache = compositionCacheStore.get().get(clip.id);
  if (!cache) return;
  const { view, palette: p } = scene;
  const y = bottom - CACHE_LINE - 2;
  const base = ctx.globalAlpha;
  ctx.save();
  ctx.fillStyle = p.fg;
  ctx.globalAlpha = base * (cache.rendered ? 0.7 : 0.15);
  ctx.fillRect(visibleStart, y, visibleEnd - visibleStart, CACHE_LINE);
  if (!cache.rendered) {
    ctx.globalAlpha = base * 0.55;
    for (const [from, to] of cache.ready) {
      const a = Math.max(x + ((from ?? 0) - sourceIn) * view.pxPerSecond, visibleStart);
      const b = Math.min(x + ((to ?? 0) - sourceIn) * view.pxPerSecond, visibleEnd, x + w);
      if (b > a) ctx.fillRect(a, y, Math.max(1, b - a), CACHE_LINE);
    }
  }
  ctx.restore();
}

/**
 * Squelette (V0, moment n° 4) : un bloc plat et discret à la place d'une vignette ou d'une
 * waveform pas encore prête. Immobile : la timeline ne s'anime jamais (moment n° 6).
 */
function skeleton(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  color: string,
) {
  if (w <= 0 || h <= 0) return;
  ctx.save();
  // Couleur du texte (claire en sombre, foncée en clair) : le bloc reste visible dans les deux thèmes.
  ctx.globalAlpha = 0.12;
  ctx.fillStyle = color;
  ctx.fillRect(x, y, w, h);
  ctx.restore();
}

/** Pastille de vitesse d'un clip (V4, audit P1-3) : « 2× », « 0,5× » ; `null` à vitesse normale. */
export function speedPill(clip: Clip, locale: string): string | null {
  if (!isRetimed(clip)) return null;
  // E1 : arrêt sur image et courbe se nomment ; un clip inversé a une vitesse négative.
  const speed = clip.props.speed;
  if (speed?.type === "freeze") return i18n.t("speed.pill.freeze");
  if (speed?.type === "curve") return i18n.t("speed.pill.curve");
  const rate = meanRate(clip);
  return rateLabel(clip.props.reversed ? -rate : rate, locale);
}

/** Rayon des clips (ambiance aérée : angles plus doux). */
export const CLIP_RADIUS = 7;
const LABEL_FONT = "600 12px Satoshi, sans-serif";
/** Épaisseur du trait des images prêtes d'une composition HyperFrames. */
const CACHE_LINE = 2;
const LABEL_PAD = 8;
/** Hauteur du dégradé sombre sous le nom, en haut du clip. */
const LABEL_GRADIENT_HEIGHT = 22;
const BADGE_FONT = "600 10px Satoshi, sans-serif";
const BADGE_HEIGHT = 14;

/** Liens (`clip.link`) qui ont un clip vidéo, calculés une fois par jeu de lignes. */
const videoLinksCache = new WeakMap<Row[], Set<string>>();

/**
 * Son lié à une vidéo (ambiance du 2026-11-24) : son nom est déjà écrit sur la vidéo juste
 * au-dessus, on ne le répète pas. Un son indépendant garde son nom.
 */
export function linkedToVideo(rows: Row[], clip: Clip): boolean {
  if (!clip.link) return false;
  let links = videoLinksCache.get(rows);
  if (!links) {
    links = new Set();
    for (const row of rows) {
      if (row.track.kind !== "video") continue;
      for (const c of row.track.clips) if (c.link) links.add(c.link);
    }
    videoLinksCache.set(rows, links);
  }
  return links.has(clip.link);
}

/** « interview_01.mp4 » → « interview_01 » (une extension courte, sans point au début). */
export function withoutExtension(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot > 0 && name.length - dot <= 6 ? name.slice(0, dot) : name;
}

// Mesures de texte gardées d'une image à l'autre : la timeline se redessine à chaque image
// de lecture, les noms ne changent presque jamais.
const textWidths = new Map<string, number>();
function measure(ctx: CanvasRenderingContext2D, font: string, text: string): number {
  const key = `${font}\u0000${text}`;
  let width = textWidths.get(key);
  if (width === undefined) {
    if (textWidths.size > 4000) textWidths.clear();
    width = ctx.measureText(text).width;
    textWidths.set(key, width);
  }
  return width;
}

/**
 * Le nom coupé proprement (« … ») pour tenir dans `available` pixels, avec `ctx.font` déjà
 * posé ; `null` s'il ne reste pas la place de trois caractères.
 */
export function fitLabel(
  ctx: CanvasRenderingContext2D,
  label: string,
  available: number,
): string | null {
  const font = ctx.font;
  if (available <= 0) return null;
  if (measure(ctx, font, label) <= available) return label;
  const ellipsis = "…";
  // Recherche par dichotomie du plus long début qui tient avec « … ».
  let lo = 0;
  let hi = label.length;
  while (lo < hi) {
    const mid = Math.ceil((lo + hi) / 2);
    if (measure(ctx, font, label.slice(0, mid).trimEnd() + ellipsis) <= available) lo = mid;
    else hi = mid - 1;
  }
  if (lo < 3) return null;
  return label.slice(0, lo).trimEnd() + ellipsis;
}

// Un dégradé par couleur de bandeau, placé à y = 0 (l'appelant translate) : aucune création par clip.
let gradientCache: { color: string; gradient: CanvasGradient } | null = null;
function labelGradient(ctx: CanvasRenderingContext2D, color: string): CanvasGradient {
  if (gradientCache?.color === color) return gradientCache.gradient;
  const gradient = ctx.createLinearGradient(0, 0, 0, LABEL_GRADIENT_HEIGHT);
  gradient.addColorStop(0, color);
  gradient.addColorStop(1, "transparent");
  gradientCache = { color, gradient };
  return gradient;
}

/**
 * Badges monochromes en bas à droite du clip (vitesse, « fx » si des effets), au-dessus de la
 * barre de suivi. Renvoie la largeur occupée (0 si rien n'a été dessiné).
 */
function drawBadges(
  ctx: CanvasRenderingContext2D,
  p: Palette,
  clip: Clip,
  x: number,
  y: number,
  w: number,
  h: number,
  visibleEnd: number,
): number {
  const badges: string[] = [];
  const speed = speedPill(clip, i18n.language);
  if (speed) badges.push(speed);
  if (badges.length === 0 || h < BADGE_HEIGHT + 4) return 0;
  ctx.font = BADGE_FONT;
  ctx.textBaseline = "middle";
  const right = Math.min(x + w, visibleEnd) - 5;
  const top = y + h - BADGE_HEIGHT - 5;
  let cursor = right;
  for (const badge of badges) {
    const bw = measure(ctx, BADGE_FONT, badge) + 10;
    if (cursor - bw < x + 6) break;
    cursor -= bw;
    ctx.fillStyle = p.labelBand;
    roundRect(ctx, cursor, top, bw, BADGE_HEIGHT, BADGE_HEIGHT / 2);
    ctx.fill();
    ctx.fillStyle = p.clipLabel;
    ctx.fillText(badge, cursor + 5, top + BADGE_HEIGHT / 2 + 0.5);
    cursor -= 4;
  }
  return cursor === right ? 0 : right - cursor - 4;
}

/**
 * Fondus (V4) : zone assombrie sous la courbe, poignées aux deux coins supérieurs ; ligne de
 * volume sur les clips audio (rubber band), d'opacité sur la vidéo si l'option est active.
 */
function drawFadesAndLines(
  ctx: CanvasRenderingContext2D,
  scene: Scene,
  row: Row,
  clip: Clip,
  x: number,
  y: number,
  w: number,
  h: number,
  duration: number,
  detail: ClipDetail,
): void {
  const { view, palette: p, overlay } = scene;
  if (h < 16 || w < 6) return;
  const preview = overlay.fade?.clipId === clip.id ? overlay.fade : null;
  let { fadeIn, fadeOut } = fadeSeconds(clip);
  if (preview?.edge === "in") fadeIn = preview.seconds;
  if (preview?.edge === "out") fadeOut = preview.seconds;
  const curveIn =
    clip.props.fade_in?.curve ?? (row.track.kind === "audio" ? "constant_power" : "s_curve");
  const curveOut = clip.props.fade_out?.curve ?? curveIn;
  const shade = (from: number, length: number, rising: boolean, curve: typeof curveIn) => {
    const px = length * view.pxPerSecond;
    if (px < 1) return;
    const x0 = x + from * view.pxPerSecond;
    ctx.beginPath();
    ctx.moveTo(x0, y);
    const steps = Math.max(4, Math.min(48, Math.round(px / 3)));
    for (let i = 0; i <= steps; i++) {
      const k = i / steps;
      const gain = fadeGain(curve, rising ? k : 1 - k);
      ctx.lineTo(x0 + k * px, y + h - gain * h);
    }
    ctx.lineTo(x0 + px, y);
    ctx.closePath();
    ctx.fillStyle = p.labelBand;
    ctx.fill();
    // La courbe elle-même, en clair.
    ctx.beginPath();
    for (let i = 0; i <= steps; i++) {
      const k = i / steps;
      const gain = fadeGain(curve, rising ? k : 1 - k);
      const px2 = x0 + k * px;
      const py = y + h - gain * h;
      if (i === 0) ctx.moveTo(px2, py);
      else ctx.lineTo(px2, py);
    }
    ctx.strokeStyle = p.clipLabel;
    ctx.globalAlpha = 0.55;
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.globalAlpha = 1;
  };
  shade(0, fadeIn, true, curveIn);
  shade(duration - fadeOut, fadeOut, false, curveOut);

  // Ligne de volume (audio, piste grande : elle se prend à la souris, `hitVolumeLine`) ou
  // d'opacité (vidéo, option d'affichage, dès la hauteur moyenne).
  const isAudio = row.track.kind === "audio";
  const line = isAudio
    ? detail === "full"
      ? { anim: clip.props.volume_db, toY: (v: number) => volumeToY(v, y, h) }
      : null
    : scene.showOpacity && detail !== "name"
      ? { anim: clip.props.opacity, toY: (v: number) => y + 2 + (1 - v) * (h - 4) }
      : null;
  if (line) {
    const delta = isAudio && overlay.volume?.clipId === clip.id ? overlay.volume.deltaDb : 0;
    const value = (v: number | null) => {
      const raw = (v ?? (isAudio ? 0 : 1)) + delta;
      return isAudio ? Math.min(VOLUME_RANGE.max, Math.max(VOLUME_RANGE.min, raw)) : raw;
    };
    ctx.beginPath();
    if (line.anim.type === "static") {
      const ly = line.toY(value(line.anim.value));
      ctx.moveTo(x, ly);
      ctx.lineTo(x + w, ly);
    } else {
      const keys = line.anim.value;
      const first = keys[0];
      if (first) ctx.moveTo(x, line.toY(value(first.value)));
      for (const key of keys) {
        ctx.lineTo(x + flicksToSeconds(key.time) * view.pxPerSecond, line.toY(value(key.value)));
      }
      const last = keys[keys.length - 1];
      if (last) ctx.lineTo(x + w, line.toY(value(last.value)));
    }
    ctx.strokeStyle = p.clipVolume;
    ctx.globalAlpha = 0.9;
    ctx.lineWidth = 1.5;
    ctx.stroke();
    ctx.globalAlpha = 1;
    ctx.lineWidth = 1;
    if (line.anim.type === "keyframed") {
      ctx.fillStyle = p.clipVolume;
      for (const key of line.anim.value) {
        const kx = x + flicksToSeconds(key.time) * view.pxPerSecond;
        ctx.beginPath();
        ctx.arc(kx, line.toY(value(key.value)), 2.5, 0, Math.PI * 2);
        ctx.fill();
      }
    }
  }

  // Poignées de fondu aux deux coins supérieurs : au survol du clip ou s'il est sélectionné.
  const hovered = overlay.hoverFade?.clipId === clip.id ? overlay.hoverFade.edge : null;
  const show =
    scene.selected.has(clip.id) ||
    hovered != null ||
    preview != null ||
    overlay.hoverClip === clip.id;
  if (show && w > 24) {
    const handle = (cx: number, active: boolean) => {
      ctx.beginPath();
      ctx.arc(cx, y + 5, active ? 4.5 : 3.5, 0, Math.PI * 2);
      ctx.fillStyle = active ? p.accent : p.clipLabel;
      ctx.fill();
      ctx.strokeStyle = p.labelBand;
      ctx.stroke();
    };
    handle(x + Math.max(4, fadeIn * view.pxPerSecond), hovered === "in" || preview?.edge === "in");
    handle(
      x + w - Math.max(4, fadeOut * view.pxPerSecond),
      hovered === "out" || preview?.edge === "out",
    );
  }
}

/**
 * Transitions d'une piste (V4) : un losange allongé sur chaque coupe, de la largeur de la
 * transition, avec un « X » (deux images qui se croisent). Sélectionnée : bord accent.
 */
function drawTransitions(
  ctx: CanvasRenderingContext2D,
  scene: Scene,
  row: Row,
  width: number,
): void {
  const { view, palette: p } = scene;
  const dragging = scene.overlay.transitionDrag;
  for (const transition of row.track.transitions ?? []) {
    // Bord glissé (US-3.8) : la transition se dessine à sa durée prévue, collée au pointeur.
    // Les fondus enchaînés audio posés avec elle (`<id>.a1`…) suivent, comme au relâchement.
    const preview =
      dragging && (transition.id === dragging.id || transition.id.startsWith(`${dragging.id}.a`))
        ? dragging
        : null;
    const span = transitionSpan(
      row.track,
      preview ? { ...transition, duration: secondsToFlicks(preview.seconds) } : transition,
    );
    if (!span) continue;
    const x0 = timeToX(span.start, view);
    const x1 = Math.max(x0 + 8, timeToX(span.end, view));
    if (x1 < 0 || x0 > width) continue;
    const top = RULER_HEIGHT + row.top - view.scrollY + row.height * 0.28;
    const h = row.height * 0.44;
    const selected = scene.selectedTransition === transition.id;
    const grips = preview || selected || scene.overlay.hoverTransition === transition.id;
    ctx.save();
    roundRect(ctx, x0, top, x1 - x0, h, 4);
    ctx.fillStyle = selected ? p.accent : p.surface;
    ctx.globalAlpha = 0.92;
    ctx.fill();
    ctx.globalAlpha = 1;
    ctx.strokeStyle = selected ? p.fg : p.borderStrong;
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.beginPath();
    ctx.moveTo(x0 + 3, top + 3);
    ctx.lineTo(x1 - 3, top + h - 3);
    ctx.moveTo(x0 + 3, top + h - 3);
    ctx.lineTo(x1 - 3, top + 3);
    ctx.strokeStyle = selected ? p.fg : p.fgMuted;
    ctx.stroke();
    if (grips) {
      // Deux poignées à cheval sur les bords : « glisser ici règle la durée ».
      ctx.fillStyle = preview || selected ? p.fg : p.accent;
      for (const gx of [x0, x1]) {
        roundRect(ctx, gx - 2, top - 3, 4, h + 6, 2);
        ctx.fill();
      }
    }
    ctx.restore();
  }
}

function drawThumbnails(
  ctx: CanvasRenderingContext2D,
  media: string,
  still: boolean,
  x: number,
  y: number,
  w: number,
  h: number,
  mediaAt: (local: number) => number,
  duration: number,
  view: View,
  visibleStart: number,
  visibleEnd: number,
  skeletonColor: string,
): void {
  // Largeur d'une vignette : celle de la première chargée, sinon un 16:9.
  const probe = thumbnail(media, still ? 0 : mediaAt(0));
  const tileW = Math.max(16, probe ? (probe.width / probe.height) * h : (h * 16) / 9);
  const tileSeconds = tileW / view.pxPerSecond;
  // Vignettes au début et à la fin ; entre les deux s'il y a la place (zoom).
  const tiles = Math.max(1, Math.floor(w / tileW));
  const quantum = still ? 1 : Math.max(0.1, tileSeconds);
  for (let i = 0; i < tiles; i++) {
    const last = i === tiles - 1 && tiles > 1;
    const tx = last ? x + w - tileW : x + i * tileW;
    if (tx + tileW < visibleStart || tx > visibleEnd) continue;
    const t = still ? 0 : last ? mediaAt(Math.max(0, duration - 0.05)) : mediaAt(i * tileSeconds);
    const image = thumbnail(media, t, quantum);
    if (image) ctx.drawImage(image, tx, y, tileW, h);
    else skeleton(ctx, tx + 1, y + 1, tileW - 2, h - 2, skeletonColor);
  }
}

// ---------------------------------------------------------------------------------------
// V5 : keyframes (résumé sur le clip, chevron, lignes de propriétés)
// ---------------------------------------------------------------------------------------

/** Point d'une keyframe : losange = linéaire, rond = easé, carré = maintien. */
function keyPath(ctx: CanvasRenderingContext2D, shape: KeyShape, x: number, y: number, r: number) {
  ctx.beginPath();
  if (shape === "circle") {
    ctx.arc(x, y, r * 0.85, 0, Math.PI * 2);
  } else if (shape === "square") {
    ctx.rect(x - r * 0.75, y - r * 0.75, r * 1.5, r * 1.5);
  } else {
    ctx.moveTo(x, y - r);
    ctx.lineTo(x + r, y);
    ctx.lineTo(x, y + r);
    ctx.lineTo(x - r, y);
    ctx.closePath();
  }
}

/** Instant affiché (secondes, relatif au clip) d'une keyframe, aperçu d'un glissement compris. */
function shownKeyTime(scene: Scene, clip: Clip, prop: PropPath, time: number): number {
  const local = flicksToSeconds(time);
  const keys = scene.overlay.keys;
  return keys?.moved.has(refKey({ clip: clip.id, prop, time })) ? keys.to(clip, local) : local;
}

/**
 * Résumé des keyframes toujours visible en bas du clip (une par instant, forme de l'easing
 * sortant), chevron des lignes dépliables, et triangle sur un bord quand un rognage cache des
 * keyframes au-delà.
 */
function drawKeySummary(
  ctx: CanvasRenderingContext2D,
  scene: Scene,
  clip: Clip,
  x: number,
  y: number,
  w: number,
  h: number,
  selected: boolean,
  detail: ClipDetail,
): void {
  const { view, palette: p } = scene;
  const props = animatedProps(clip);
  if (props.length === 0) return;
  const duration = flicksToSeconds(clip.duration);
  const seen = new Map<number, Easing>();
  let hiddenBefore = false;
  let hiddenAfter = false;
  for (const prop of props) {
    for (const k of keysOf(clip, prop)) {
      const t = shownKeyTime(scene, clip, prop, k.time);
      if (t < 0) hiddenBefore = true;
      else if (t > duration + 1e-9) hiddenAfter = true;
      else if (!seen.has(t)) seen.set(t, k.easing);
    }
  }
  const ky = y + h - 6;
  // Losanges et triangles de rognage : piste grande seulement ; le chevron dès la moyenne.
  const full = detail === "full";
  ctx.fillStyle = selected ? p.fg : p.fgMuted;
  for (const [t, easing] of full ? seen : []) {
    keyPath(ctx, keyShape(easing), x + t * view.pxPerSecond, ky, 3.5);
    ctx.fill();
  }
  // Rognage : des keyframes existent hors de la partie visible du clip.
  ctx.fillStyle = p.marker;
  if (full && hiddenBefore) {
    ctx.beginPath();
    ctx.moveTo(x + 1, ky - 4);
    ctx.lineTo(x + 6, ky);
    ctx.lineTo(x + 1, ky + 4);
    ctx.closePath();
    ctx.fill();
  }
  if (full && hiddenAfter) {
    ctx.beginPath();
    ctx.moveTo(x + w - 1, ky - 4);
    ctx.lineTo(x + w - 6, ky);
    ctx.lineTo(x + w - 1, ky + 4);
    ctx.closePath();
    ctx.fill();
  }
  // Chevron : déplier les lignes des propriétés animées sous le clip.
  if (detail !== "name" && w >= CHEVRON_MIN_WIDTH) {
    const open = scene.expanded?.has(clip.id) ?? false;
    const cx = x + w - 3 - CHEVRON_SIZE / 2;
    const cy = y + 2 + CHEVRON_SIZE / 2;
    ctx.fillStyle = p.labelBand;
    roundRect(ctx, cx - CHEVRON_SIZE / 2, cy - CHEVRON_SIZE / 2, CHEVRON_SIZE, CHEVRON_SIZE, 3);
    ctx.fill();
    ctx.strokeStyle = open ? p.accent : p.clipLabel;
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    if (open) {
      ctx.moveTo(cx - 4, cy + 2);
      ctx.lineTo(cx, cy - 2);
      ctx.lineTo(cx + 4, cy + 2);
    } else {
      ctx.moveTo(cx - 4, cy - 2);
      ctx.lineTo(cx, cy + 2);
      ctx.lineTo(cx + 4, cy - 2);
    }
    ctx.stroke();
    ctx.lineWidth = 1;
  }
}

/**
 * Étendue (secondes de la séquence) des keyframes choisies, aperçu d'un glissement compris :
 * là où se dessinent les poignées de bord du bloc (0.6-A). `null` sous deux instants.
 */
function shownBlock(scene: Scene): { first: number; last: number } | null {
  const chosen = scene.selectedKeys;
  if (!chosen || chosen.size < 2) return null;
  let first = Number.POSITIVE_INFINITY;
  let last = Number.NEGATIVE_INFINITY;
  for (const row of scene.rows) {
    for (const prop of row.lanes) {
      for (const clip of row.track.clips) {
        if (!scene.expanded?.has(clip.id)) continue;
        for (const k of keysOf(clip, prop)) {
          if (!chosen.has(refKey({ clip: clip.id, prop, time: k.time }))) continue;
          const at = flicksToSeconds(clip.timeline_start) + shownKeyTime(scene, clip, prop, k.time);
          first = Math.min(first, at);
          last = Math.max(last, at);
        }
      }
    }
  }
  return last > first ? { first, last } : null;
}

/** Poignées `[` et `]` du bloc choisi dans une ligne qui porte une keyframe choisie. */
function drawBlockEdges(
  ctx: CanvasRenderingContext2D,
  scene: Scene,
  block: { first: number; last: number },
  top: number,
) {
  const p = scene.palette;
  const y0 = top + 4;
  const y1 = top + LANE_HEIGHT - 5;
  ctx.strokeStyle = p.accent;
  ctx.lineWidth = 2;
  for (const [x, dir] of [
    [timeToX(block.first, scene.view) - BLOCK_EDGE_GAP, 1],
    [timeToX(block.last, scene.view) + BLOCK_EDGE_GAP, -1],
  ] as const) {
    ctx.beginPath();
    ctx.moveTo(x + 3 * dir, y0);
    ctx.lineTo(x, y0);
    ctx.lineTo(x, y1);
    ctx.lineTo(x + 3 * dir, y1);
    ctx.stroke();
  }
  ctx.lineWidth = 1;
}

/** Lignes des propriétés animées des clips dépliés, sous la zone des clips de la piste. */
function drawLanes(ctx: CanvasRenderingContext2D, scene: Scene, row: Row, width: number): void {
  if (row.lanes.length === 0) return;
  const { view, palette: p } = scene;
  const base = RULER_HEIGHT + row.top - scene.view.scrollY + row.height;
  const block = shownBlock(scene);
  row.lanes.forEach((prop, index) => {
    const top = base + index * LANE_HEIGHT;
    let laneChosen = false;
    const mid = top + LANE_HEIGHT / 2;
    ctx.fillStyle = p.surface;
    ctx.fillRect(0, top, width, LANE_HEIGHT - 1);
    for (const clip of row.track.clips) {
      if (!scene.expanded?.has(clip.id)) continue;
      const x0 = timeToX(flicksToSeconds(clip.timeline_start), view);
      const x1 = x0 + flicksToSeconds(clip.duration) * view.pxPerSecond;
      if (x1 < 0 || x0 > width) continue;
      // Étendue du clip dans la ligne : on voit à quel clip appartiennent les points.
      ctx.fillStyle = p.lane;
      ctx.fillRect(x0, top + 2, x1 - x0, LANE_HEIGHT - 5);
      const keys = keysOf(clip, prop)
        .map((k) => ({ k, t: shownKeyTime(scene, clip, prop, k.time) }))
        .filter(({ t }) => t >= 0 && t <= flicksToSeconds(clip.duration) + 1e-9)
        .sort((a, b) => a.t - b.t);
      // Segments : la courbe d'easing de la keyframe de gauche (celle qu'applique le moteur),
      // de bas en haut, pour lire « démarre lentement, freine » sans ouvrir l'éditeur de
      // courbe. Accentuée si la keyframe de gauche est choisie.
      keys.forEach(({ k, t }, i) => {
        const next = keys[i + 1];
        if (!next) return;
        const chosen = scene.selectedKeys?.has(refKey({ clip: clip.id, prop, time: k.time }));
        ctx.strokeStyle = chosen ? p.accent : p.borderStrong;
        ctx.lineWidth = chosen ? 2 : 1;
        easingSegment(
          ctx,
          k.easing,
          x0 + t * view.pxPerSecond,
          x0 + next.t * view.pxPerSecond,
          mid,
        );
      });
      ctx.lineWidth = 1;
      for (const { k, t } of keys) {
        const kx = x0 + t * view.pxPerSecond;
        const chosen = scene.selectedKeys?.has(refKey({ clip: clip.id, prop, time: k.time }));
        if (chosen) laneChosen = true;
        keyPath(ctx, keyShape(k.easing), kx, mid, 5);
        ctx.fillStyle = chosen ? p.accent : p.fg;
        ctx.fill();
        ctx.strokeStyle = p.bg;
        ctx.stroke();
      }
    }
    if (block && laneChosen) drawBlockEdges(ctx, scene, block, top);
  });
}

/** Demi-hauteur de la courbe d'un segment (sous les keyframes de 5 px de rayon). */
const SEGMENT_AMPLITUDE = 5;

/**
 * Trace l'easing d'un segment entre `xa` et `xb` : progression de 0 (bas) à 1 (haut). Trop
 * court pour se lire (< 16 px) : un trait plat. Un pas tous les 3 px, 32 au plus (budget de
 * dessin des 500 clips, `draw.perf.test.ts`).
 */
function easingSegment(
  ctx: CanvasRenderingContext2D,
  easing: Easing,
  xa: number,
  xb: number,
  mid: number,
) {
  const width = xb - xa;
  ctx.beginPath();
  if (width < 16) {
    ctx.moveTo(xa, mid + 0.5);
    ctx.lineTo(xb, mid + 0.5);
    ctx.stroke();
    return;
  }
  const steps = Math.min(32, Math.ceil(width / 3));
  for (let s = 0; s <= steps; s += 1) {
    const u = s / steps;
    const y = mid + 0.5 + SEGMENT_AMPLITUDE - 2 * SEGMENT_AMPLITUDE * ease(easing, u);
    if (s === 0) ctx.moveTo(xa, y);
    else ctx.lineTo(xa + u * width, y);
  }
  ctx.stroke();
}

/**
 * Couleur de l'icône de groupe : celle du fond du groupe s'il est uni, sinon l'accent (un
 * groupe sans fond n'a pas de couleur propre ; même accent que ses enfants cernés).
 */
export function groupIconColor(group: Clip, accent: string): string {
  if (group.source.type !== "group") return accent;
  const fill = group.source.background?.fill;
  return fill?.type === "solid" ? fill.color : accent;
}

/** Icône de groupe (pile de deux calques) en bas à gauche d'un enfant de groupe (0.6-G). */
function drawGroupIcon(ctx: CanvasRenderingContext2D, scene: Scene, row: Row, clip: Clip): void {
  const group = parentGroup(scene.rows, clip);
  const rect = group ? groupIconRect(row, clip, scene.view) : null;
  if (!group || !rect) return;
  const { palette: p, view } = scene;
  const x = rect.x;
  const y = rect.y + RULER_HEIGHT - view.scrollY;
  const s = rect.size;
  ctx.save();
  ctx.fillStyle = p.labelBand;
  roundRect(ctx, x, y, s, s, 4);
  ctx.fill();
  ctx.strokeStyle = groupIconColor(group, p.accent);
  ctx.lineWidth = 1.25;
  // Deux calques décalés, comme le clip groupe lui-même.
  roundRect(ctx, x + 3.5, y + 3.5, s - 8, s - 8, 1.5);
  ctx.stroke();
  roundRect(ctx, x + 5.5, y + 5.5, s - 8, s - 8, 1.5);
  ctx.stroke();
  ctx.restore();
}
/** Vrai si le parent de `clip` est un groupe sélectionné (0.6-G). */
function inSelectedGroup(scene: Scene, clip: Clip): boolean {
  const parent = clip.props.parent;
  if (!parent || !scene.selected.has(parent)) return false;
  return scene.rows.some((r) =>
    r.track.clips.some((c) => c.id === parent && c.source.type === "group"),
  );
}

/**
 * Dossier replié (0.6.1) : les clips de ses pistes cachées en mini-barres dans le clip du groupe,
 * à leur instant exact, de la couleur de leur type ; un enfant sélectionné est d'accent.
 */
function drawMiniBars(ctx: CanvasRenderingContext2D, scene: Scene, row: Row, group: Clip): void {
  const { palette: p, view } = scene;
  const dy = RULER_HEIGHT - view.scrollY;
  for (const bar of row.minis?.bars ?? []) {
    const rect = miniBarRect(row, group, bar, view);
    if (!rect) continue;
    const color = clipColor(p, "video", bar.clip);
    const selected = scene.selected.has(bar.clip.id);
    // Nul, groupe imbriqué, caméra : pas de couleur propre, le trait discret des pistes.
    ctx.fillStyle = selected ? p.accent : color === p.surface ? p.fgSubtle : color;
    roundRect(ctx, rect.x, rect.y + dy, Math.max(1, rect.w), rect.h, Math.min(2, rect.h / 2));
    ctx.fill();
  }
}
