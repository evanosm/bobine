import { thumbnail, waveform } from "../../project/mediaAssets";
import {
  BAND_PAD,
  type BandLayout,
  bandLabel,
  bandTickStep,
  bandX,
  type PillRect,
  PLAN_GAP,
  type Plan,
  type VoicePart,
} from "./band";
import type { Palette } from "./draw";
import { roundRectPath } from "./roundRectPath";

export type BandScene = {
  width: number;
  height: number;
  layout: BandLayout;
  duration: number;
  plans: readonly Plan[];
  pills: readonly PillRect[];
  voice: readonly VoicePart[];
  /** Zones que Bob propose de retirer (secondes) : hachurées en rouge. */
  cuts: readonly { start: number; end: number }[];
  selected: ReadonlySet<string>;
  palette: Palette;
};

const STRIP_RADIUS = 12;
const PLAN_RADIUS = 6;
const WAVE_RADIUS = 10;

/**
 * Dessin de la bande (Scène, 0.6.1). Les vignettes et formes d'onde sont celles de la timeline
 * (`mediaAssets` : mêmes caches, aucun décodage en plus) ; une vignette pas encore prête laisse
 * un bloc plat, jamais de spinner. La tête de lecture n'est pas ici : elle bouge à chaque image
 * et vit dans le DOM (`BandView`).
 */
export function drawBand(ctx: CanvasRenderingContext2D, scene: BandScene): void {
  const { width, height, palette: p } = scene;
  ctx.clearRect(0, 0, width, height);
  drawBandRuler(ctx, scene);
  drawStrip(ctx, scene);
  drawVoice(ctx, scene);
  drawPills(ctx, scene);
  drawCuts(ctx, scene, p);
}

function drawBandRuler(ctx: CanvasRenderingContext2D, scene: BandScene): void {
  const { width, duration, layout, palette: p } = scene;
  const step = bandTickStep(duration, width);
  const bottom = layout.ruler.y + layout.ruler.h;
  ctx.font = "500 10.5px Satoshi, sans-serif";
  ctx.textBaseline = "top";
  for (let i = 0; i * step <= duration + 1e-6; i++) {
    const t = i * step;
    const x = Math.round(bandX(t, duration, width)) + 0.5;
    ctx.fillStyle = p.borderStrong;
    ctx.fillRect(x - 0.5, bottom - 9, 1, 9);
    // Quarts de pas : repères courts.
    for (let k = 1; k < 4 && t + (k * step) / 4 <= duration; k++) {
      const mx = Math.round(bandX(t + (k * step) / 4, duration, width)) + 0.5;
      ctx.fillRect(mx - 0.5, bottom - 5, 1, 5);
    }
    // Le dernier repère tombe souvent au bord : son libellé reste dans la bande.
    if (x + 40 < width) {
      ctx.fillStyle = p.fgSubtle;
      ctx.fillText(bandLabel(t), x + 5, layout.ruler.y + 1);
    }
  }
}

function drawStrip(ctx: CanvasRenderingContext2D, scene: BandScene): void {
  const { width, duration, layout, palette: p } = scene;
  const { y, h } = layout.strip;
  const left = BAND_PAD;
  const inner = width - 2 * BAND_PAD;
  ctx.save();
  ctx.beginPath();
  roundRectPath(ctx, left, y, inner, h, STRIP_RADIUS);
  ctx.clip();
  ctx.fillStyle = p.lane;
  ctx.fillRect(left, y, inner, h);
  const pxPerSecond = inner / duration;
  for (const plan of scene.plans) {
    const x0 = bandX(plan.start, duration, width) + PLAN_GAP / 2;
    const x1 = bandX(plan.end, duration, width) - PLAN_GAP / 2;
    const w = x1 - x0;
    if (w < 1) continue;
    ctx.save();
    ctx.beginPath();
    roundRectPath(ctx, x0, y, w, h, Math.min(PLAN_RADIUS, w / 2));
    ctx.clip();
    ctx.fillStyle = p.clipVideo;
    ctx.fillRect(x0, y, w, h);
    drawPlanThumbs(ctx, plan, x0, y, w, h, pxPerSecond, p.fg);
    ctx.restore();
    if (scene.selected.has(plan.clip)) {
      ctx.strokeStyle = p.accent;
      ctx.lineWidth = 2;
      ctx.beginPath();
      roundRectPath(ctx, x0 + 1, y + 1, w - 2, h - 2, Math.min(PLAN_RADIUS, w / 2));
      ctx.stroke();
      ctx.lineWidth = 1;
    }
  }
  ctx.restore();
}

/** Vignettes d'un plan en mosaïque, chacune prise à son instant, recadrées sans déformation. */
function drawPlanThumbs(
  ctx: CanvasRenderingContext2D,
  plan: Plan,
  x: number,
  y: number,
  w: number,
  h: number,
  pxPerSecond: number,
  skeletonColor: string,
): void {
  const probe = thumbnail(plan.media, plan.mediaAt(plan.start));
  const tileW = Math.max(24, probe ? (probe.width / probe.height) * h : (h * 16) / 9);
  const tileSeconds = tileW / pxPerSecond;
  const quantum = Math.max(0.1, tileSeconds);
  for (let tx = x; tx < x + w; tx += tileW) {
    const dw = Math.min(tileW, x + w - tx);
    const at = plan.start + (tx - x + dw / 2) / pxPerSecond;
    const image = thumbnail(plan.media, plan.mediaAt(Math.min(at, plan.end - 0.05)), quantum);
    if (!image) {
      ctx.save();
      ctx.globalAlpha = 0.12;
      ctx.fillStyle = skeletonColor;
      ctx.fillRect(tx + 1, y + 1, dw - 2, h - 2);
      ctx.restore();
      continue;
    }
    // Recadrage au centre (« cover ») : la dernière vignette, plus étroite, n'est pas écrasée.
    const scale = Math.max(dw / image.width, h / image.height);
    const sw = dw / scale;
    const sh = h / scale;
    ctx.drawImage(image, (image.width - sw) / 2, (image.height - sh) / 2, sw, sh, tx, y, dw, h);
  }
}

function drawVoice(ctx: CanvasRenderingContext2D, scene: BandScene): void {
  const { width, duration, layout, palette: p } = scene;
  const { y, h } = layout.wave;
  const left = BAND_PAD;
  const inner = width - 2 * BAND_PAD;
  ctx.save();
  ctx.beginPath();
  roundRectPath(ctx, left, y, inner, h, WAVE_RADIUS);
  ctx.clip();
  ctx.fillStyle = p.clipAudio;
  ctx.globalAlpha = 0.22;
  ctx.fillRect(left, y, inner, h);
  ctx.globalAlpha = 1;
  const pxPerSecond = inner / duration;
  const mid = y + h / 2;
  const amp = h / 2 - 4;
  ctx.fillStyle = p.waveform;
  for (const part of scene.voice) {
    const peaks = waveform(part.media, part.stream, pxPerSecond);
    if (!peaks) continue;
    const x0 = Math.max(left, Math.floor(bandX(part.start, duration, width)));
    const x1 = Math.min(left + inner, Math.ceil(bandX(part.end, duration, width)));
    const pick = (index: number, side: 0 | 1) => peaks.peaks[index * 2 + side] ?? 0;
    for (let px = x0; px < x1; px++) {
      const t0 = part.start + (px - bandX(part.start, duration, width)) / pxPerSecond;
      const fa = part.mediaAt(t0) * peaks.bucketsPerSecond;
      const fb = part.mediaAt(t0 + 1 / pxPerSecond) * peaks.bucketsPerSecond;
      let lo = 0;
      let hi = 0;
      const b0 = Math.floor(Math.min(fa, fb));
      const b1 = Math.max(b0 + 1, Math.floor(Math.max(fa, fb)));
      for (let b = b0; b < b1; b++) {
        lo = Math.min(lo, pick(b, 0));
        hi = Math.max(hi, pick(b, 1));
      }
      const top = Math.min(mid - 0.5, mid - (hi / 127) * amp);
      const bottom = Math.max(mid + 0.5, mid - (lo / 127) * amp);
      ctx.fillRect(px, top, 1, bottom - top);
    }
  }
  ctx.restore();
}

function drawPills(ctx: CanvasRenderingContext2D, scene: BandScene): void {
  const { layout, palette: p } = scene;
  const { y, h } = layout.pills;
  ctx.font = "600 11.5px Satoshi, sans-serif";
  ctx.textBaseline = "middle";
  for (const pill of scene.pills) {
    ctx.save();
    ctx.beginPath();
    roundRectPath(ctx, pill.x, y, pill.w, h, h / 2);
    ctx.fillStyle = p.clipGraphic;
    ctx.fill();
    if (scene.selected.has(pill.clip)) {
      ctx.strokeStyle = p.accent;
      ctx.lineWidth = 2;
      ctx.stroke();
    }
    ctx.clip();
    ctx.fillStyle = "#fff";
    ctx.fillText(pill.label, pill.x + 10, y + h / 2 + 0.5, Math.max(0, pill.w - 20));
    ctx.restore();
  }
}

/** Proposition de Bob : rayures à 135° et bord tireté de 1,5 px, de la règle à la voix. */
function drawCuts(ctx: CanvasRenderingContext2D, scene: BandScene, p: Palette): void {
  const { width, duration, layout } = scene;
  const top = layout.strip.y - 4;
  const h = layout.wave.y + layout.wave.h + 4 - top;
  for (const cut of scene.cuts) {
    const x0 = bandX(cut.start, duration, width);
    const w = Math.max(4, bandX(cut.end, duration, width) - x0);
    proposalZone(ctx, x0, top, w, h, p);
  }
}

/** Zone proposée par Bob (bande ET pistes) : un seul dessin. */
export function proposalZone(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  p: Pick<Palette, "accent">,
  radius = 8,
): void {
  const r = Math.min(radius, w / 2, h / 2);
  ctx.save();
  ctx.beginPath();
  roundRectPath(ctx, x, y, w, h, r);
  ctx.clip();
  // Voile léger : la zone se lit aussi sur une image claire.
  ctx.fillStyle = p.accent;
  ctx.globalAlpha = 0.14;
  ctx.fillRect(x, y, w, h);
  ctx.strokeStyle = p.accent;
  ctx.globalAlpha = 0.45;
  ctx.lineWidth = 3;
  ctx.beginPath();
  for (let hx = x - h; hx < x + w; hx += 8) {
    ctx.moveTo(hx, y + h);
    ctx.lineTo(hx + h, y);
  }
  ctx.stroke();
  ctx.restore();
  ctx.save();
  ctx.strokeStyle = p.accent;
  ctx.lineWidth = 1.5;
  ctx.setLineDash([4, 3]);
  ctx.beginPath();
  roundRectPath(ctx, x + 0.75, y + 0.75, w - 1.5, h - 1.5, r);
  ctx.stroke();
  ctx.restore();
}
