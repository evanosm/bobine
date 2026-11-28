import { describe, expect, it, vi } from "vitest";
import type { Clip, Sequence, Track } from "../../bindings";
import { levelFor, peakLevels } from "../../project/peaks";
import { FLICKS_PER_SECOND } from "../../time";
import { drawTimeline, EMPTY_OVERLAY, type Palette } from "./draw";
import { layoutRows } from "./geometry";

// Pas de Tauri dans les tests : vignettes « pas encore prêtes ».
// Waveforms factices (1 h à 100 seaux/s) : le chemin le plus lourd est mesuré aussi.
const levels = peakLevels({
  bucketsPerSecond: 100,
  peaks: Int8Array.from({ length: 720_000 }, (_, i) => ((i * 37) % 255) - 127),
});
vi.mock("../../project/mediaAssets", () => ({
  thumbnail: () => null,
  waveform: (_m: string, _s: number, px: number) => levelFor(levels, px),
}));

/**
 * Critère de knowledge/04 : 500 clips sur la timeline, zoom et défilement à 60 fps.
 * Ce test mesure le coût JavaScript d'une image (le dessin réel du canvas est fait par le
 * navigateur, hors de portée d'un test) sur un contexte 2D factice : il doit rester bien
 * en dessous des 16,7 ms d'une image à 60 fps.
 */
const s = (seconds: number) => seconds * FLICKS_PER_SECOND;

function clip(id: string, start: number): Clip {
  return {
    id,
    source: { type: "media", id: "m" },
    link: null,
    timeline_start: s(start),
    source_in: 0,
    duration: s(1.5),
    enabled: true,
    audio_stream: 0,
    props: {
      volume_db: { type: "static", value: 0 },
      opacity: {
        type: "keyframed",
        value: [
          { time: 0, value: 0, easing: { type: "linear" } },
          { time: s(1), value: 1, easing: { type: "linear" } },
        ],
      },
      transform: {
        position: { type: "static", value: { x: 0, y: 0 } },
        scale: { type: "static", value: 1 },
        rotation: { type: "static", value: 0 },
      },
    },
  };
}

/** Contexte 2D factice : chaque méthode ne fait rien, `measureText` renvoie une largeur. */
function fakeContext(): CanvasRenderingContext2D {
  const target: Record<string, unknown> = {
    measureText: (text: string) => ({ width: text.length * 6 }),
  };
  return new Proxy(target, {
    get: (t, key: string) => (key in t ? t[key] : () => undefined),
    set: () => true,
  }) as unknown as CanvasRenderingContext2D;
}

/** 5 pistes de 100 clips (200 s), chaque clip avec une opacité animée. */
function bigSequence(): Sequence {
  const tracks: Track[] = Array.from({ length: 5 }, (_, t) => ({
    id: `t${t}`,
    kind: t < 3 ? "video" : "audio",
    name: `T${t}`,
    muted: false,
    solo: false,
    locked: false,
    clips: Array.from({ length: 100 }, (_, i) => clip(`c${t}-${i}`, i * 2)),
  }));
  const sequence: Sequence = {
    id: "s",
    name: "S",
    width: 1920,
    height: 1080,
    fps: { num: 30, den: 1 },
    sample_rate: 48000,
    auto_settings: false,
    tracks,
    markers: [
      {
        id: "mk",
        time: s(3),
        duration: 0,
        label: "Plan",
        color: "yellow",
        author: null,
        resolved: false,
      },
    ],
  };
  return sequence;
}

/** Coût moyen d'une image (ms), toute la séquence visible. */
function perFrameMs(
  sequence: Sequence,
  rows: ReturnType<typeof layoutRows>,
  extra: Partial<Parameters<typeof drawTimeline>[3]> = {},
): number {
  const palette = new Proxy({}, { get: () => "#888" }) as Palette;
  const ctx = fakeContext();
  const frames = 120;
  const started = performance.now();
  for (let i = 0; i < frames; i++) {
    // Zoom arrière : toute la séquence (200 s) est visible, les 500 clips sont dessinés.
    drawTimeline(ctx, 1600, 400, {
      sequence,
      rows,
      view: { pxPerSecond: 8 + (i % 4), scrollX: 0, scrollY: 0 },
      fps: sequence.fps,
      selected: new Set(["c0-1"]),
      selectedMarker: null,
      inOut: { in: null, out: null },
      proposal: null,
      palette,
      overlay: EMPTY_OVERLAY,
      media: new Map([["m", { name: "plan.mp4", kind: "video" }]]),
      ...extra,
    });
  }
  return (performance.now() - started) / frames;
}

// Budget par image : 4 ms sur un poste de dev. Les machines partagées de la CI sont environ deux fois plus lentes
// (7,1 ms mesurées le 2026-11-28 pour un code à ~3,5 ms en local) : 8 ms y gardent la même marge sous les 16,7 ms.
// Vitest tourne sous Node, mais les types de l'UI ne déclarent pas `process`.
const env = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env;
const BUDGET_MS = env?.CI ? 8 : 4;

describe("performance du dessin de la timeline", () => {
  it("une image avec 500 clips coûte moins de 4 ms de JavaScript (8 en CI)", () => {
    const sequence = bigSequence();
    expect(perFrameMs(sequence, layoutRows(sequence, {}))).toBeLessThan(BUDGET_MS);
  });

  it("les lignes de keyframes dépliées des 500 clips restent sous 4 ms par image, 8 en CI (V5)", () => {
    const sequence = bigSequence();
    const expanded = new Set(sequence.tracks.flatMap((t) => t.clips.map((c) => c.id)));
    const rows = layoutRows(sequence, {}, expanded);
    expect(rows[0]?.lanes).toEqual(["opacity"]);
    const ms = perFrameMs(sequence, rows, {
      expanded,
      selectedKeys: new Set([`c0-1|opacity|0`, `c0-1|opacity|${s(1)}`]),
    });
    console.info(`timeline, 500 clips dépliés : ${ms.toFixed(2)} ms par image`);
    expect(ms).toBeLessThan(BUDGET_MS);
  });
});
