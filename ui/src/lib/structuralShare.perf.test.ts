import { describe, expect, it } from "vitest";
import { structuralShare } from "./structuralShare";

/**
 * T2 : côté UI, un geste coûte la lecture du projet reçu (JSON) et son partage structurel. Sur un
 * projet d'une heure et 500 clips, les deux ensemble restent bien sous une image (16 ms) : ici 8 ms,
 * pour laisser la place au rendu React. Chronométré : ne pas lancer avec `cargo test` en parallèle.
 */
function clip(i: number) {
  return {
    id: `c${i}`,
    source: { type: "media", id: "rush" },
    link: `l${i}`,
    timeline_start: i * 1_014_048_000,
    source_in: i * 1_014_048_000,
    duration: 1_014_048_000,
    enabled: true,
    audio_stream: 0,
    props: {
      volume_db: { type: "static", value: 0 },
      opacity: { type: "static", value: 1 },
      position: { type: "static", value: { x: 0, y: 0 } },
      scale: { type: "static", value: 1 },
      rotation: { type: "static", value: 0 },
      fade_in: null,
      fade_out: null,
      speed: { type: "constant", rate: { num: 1, den: 1 } },
      clean_voice: 0,
    },
  };
}

function project(moved: number) {
  const video = Array.from({ length: 250 }, (_, i) => clip(i));
  const audio = Array.from({ length: 250 }, (_, i) => ({ ...clip(i), id: `c${i}.a1` }));
  const last = video.at(-1);
  if (last) last.timeline_start = moved;
  return {
    id: "p",
    media: [{ id: "rush", path: "/rush.mov" }],
    sequences: [
      {
        id: "s",
        tracks: [
          { id: "v1", clips: video },
          { id: "a1", clips: audio },
        ],
      },
    ],
  };
}

describe("structuralShare on a large project", () => {
  it("parses and shares an hour-long project of 500 clips in under 8 ms", () => {
    let previous = JSON.parse(JSON.stringify(project(0)));
    const times: number[] = [];
    for (let i = 1; i <= 15; i++) {
      const payload = JSON.stringify(project(i));
      const started = performance.now();
      previous = structuralShare(previous, JSON.parse(payload));
      times.push(performance.now() - started);
    }
    times.sort((a, b) => a - b);
    const median = times[Math.floor(times.length / 2)];
    expect(median).toBeLessThan(8);
  });
});
