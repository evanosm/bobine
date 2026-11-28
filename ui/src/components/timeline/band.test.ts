import { describe, expect, it } from "vitest";
import type { Clip, Sequence, Track } from "../../bindings";
import { FLICKS_PER_SECOND } from "../../time";
import {
  BAND_PAD,
  bandDuration,
  bandHit,
  bandLabel,
  bandLayout,
  bandTickStep,
  bandTime,
  bandX,
  filmstrip,
  pillRects,
  titlePills,
  voiceParts,
} from "./band";
import { BAND_HEIGHT, dragHeight, nearestMode } from "./timelineMode";

const s = (seconds: number) => seconds * FLICKS_PER_SECOND;

function clip(id: string, source: Clip["source"], start: number, duration: number): Clip {
  return {
    id,
    source,
    timeline_start: s(start),
    source_in: 0,
    duration: s(duration),
    enabled: true,
    props: {},
  } as unknown as Clip;
}

const media = (id: string) => ({ type: "media", id }) as Clip["source"];
const text = { type: "text", text: "Léa Martin" } as unknown as Clip["source"];

function track(id: string, kind: Track["kind"], clips: Clip[]): Track {
  return { id, kind, name: id, muted: false, clips } as unknown as Track;
}

function sequence(tracks: Track[]): Sequence {
  return { id: "s", tracks, markers: [], fps: { num: 30, den: 1 } } as unknown as Sequence;
}

describe("bande de la Scène", () => {
  it("montre toute la séquence sur la largeur, de la marge gauche à la marge droite", () => {
    expect(bandX(0, 60, 1000)).toBe(BAND_PAD);
    expect(bandX(60, 60, 1000)).toBe(1000 - BAND_PAD);
    expect(bandTime(500, 60, 1000)).toBeCloseTo(30);
    // Hors de la bande : borné à la séquence.
    expect(bandTime(-50, 60, 1000)).toBe(0);
    expect(bandTime(5000, 60, 1000)).toBe(60);
  });

  it("garde une règle de 10 s pour une séquence vide", () => {
    expect(bandDuration(null)).toBe(10);
    expect(bandDuration(sequence([track("v", "video", [clip("a", media("m"), 0, 95)])]))).toBe(95);
  });

  it("espace les repères de la règle d'au moins 72 px", () => {
    // 24 min sur 1368 px utiles : un repère toutes les 2 min (114 px).
    expect(bandTickStep(24 * 60, 1400)).toBe(120);
    expect(bandTickStep(10, 1400)).toBe(1);
    expect(bandLabel(0)).toBe("0:00");
    expect(bandLabel(150)).toBe("2:30");
    expect(bandLabel(3720)).toBe("1:02:00");
  });

  it("donne à la bande d'images la place qui reste, sans dépasser 96 px", () => {
    const tall = bandLayout(400);
    expect(tall.strip.h).toBe(96);
    const band = bandLayout(187);
    expect(band.wave.y + band.wave.h).toBeLessThanOrEqual(187);
    expect(band.strip.y).toBeGreaterThan(band.pills.y + band.pills.h);
  });

  it("montre ce qu'on voit : un plan de la piste du dessus recouvre celui du dessous", () => {
    const seq = sequence([
      track("v2", "video", [clip("broll", media("b"), 4, 2)]),
      track("v1", "video", [clip("plateau", media("p"), 0, 10)]),
      track("a1", "audio", [clip("voix", media("p"), 0, 10)]),
    ]);
    const plans = filmstrip(seq, () => true);
    expect(plans.map((p) => [p.clip, p.start, p.end])).toEqual([
      ["plateau", 0, 4],
      ["broll", 4, 6],
      ["plateau", 6, 10],
    ]);
    // L'instant du média suit le clip : 7 s de séquence = 7 s du plateau.
    expect(plans[2]?.mediaAt(7)).toBeCloseTo(7);
  });

  it("laisse hors de la bande d'images les pistes masquées, les clips coupés et les sons", () => {
    const hidden = { ...track("v2", "video", [clip("x", media("b"), 0, 5)]), muted: true };
    const off = { ...clip("off", media("p"), 5, 5), enabled: false };
    const seq = sequence([hidden, track("v1", "video", [clip("on", media("p"), 0, 5), off])]);
    expect(filmstrip(seq, (id) => id !== "son").map((p) => p.clip)).toEqual(["on"]);
    const audioOnly = sequence([track("v1", "video", [clip("mp3", media("son"), 0, 5)])]);
    expect(filmstrip(audioOnly, (id) => id !== "son")).toEqual([]);
  });

  it("met les titres en pastilles, pas les enfants d'un groupe", () => {
    const child = { ...clip("enfant", text, 0, 2), props: { parent: "g" } } as Clip;
    const seq = sequence([
      track("v2", "video", [clip("titre", text, 1, 3), child]),
      track("v1", "video", [clip("plan", media("p"), 0, 10)]),
    ]);
    expect(titlePills(seq).map((p) => p.clip.id)).toEqual(["titre"]);
  });

  it("élargit une pastille courte pour que son nom se lise, sans sortir de la bande", () => {
    const seq = sequence([track("v", "video", [clip("t", text, 0, 1), clip("u", text, 59, 1)])]);
    const rects = pillRects(
      titlePills(seq),
      60,
      1000,
      () => "Léa Martin",
      (label) => label.length * 6,
    );
    expect(rects[0]?.w).toBe(80);
    expect((rects[1]?.x ?? 0) + (rects[1]?.w ?? 0)).toBeLessThanOrEqual(1000 - BAND_PAD);
  });

  it("prend la voix sur la première piste audio qui a des clips", () => {
    const seq = sequence([
      track("v1", "video", [clip("plan", media("p"), 0, 10)]),
      track("a0", "audio", []),
      track("a1", "audio", [clip("voix", media("p"), 0, 10)]),
      track("a2", "audio", [clip("musique", media("m"), 0, 10)]),
    ]);
    expect(voiceParts(seq).map((p) => p.clip)).toEqual(["voix"]);
  });

  it("au clic, choisit la pastille ou le plan sous le pointeur, rien sur la règle", () => {
    const seq = sequence([
      track("v2", "video", [clip("titre", text, 0, 10)]),
      track("v1", "video", [clip("plan", media("p"), 0, 60)]),
    ]);
    const layout = bandLayout(187);
    const plans = filmstrip(seq, () => true);
    const pills = pillRects(
      titlePills(seq),
      60,
      1000,
      () => "T",
      () => 10,
    );
    const hit = (y: number) => bandHit(100, y, layout, plans, pills, 60, 1000);
    expect(hit(layout.pills.y + 5)).toBe("titre");
    expect(hit(layout.strip.y + 5)).toBe("plan");
    expect(hit(layout.ruler.y + 5)).toBeNull();
  });
});

describe("poignée de la timeline", () => {
  it("suit le pointeur : monter agrandit le panneau, dans ses bornes", () => {
    expect(dragHeight(260, -100, 700)).toBe(360);
    expect(dragHeight(260, -900, 700)).toBe(700);
    expect(dragHeight(260, 300, 700)).toBe(200);
  });

  it("relâchée, se pose sur le mode le plus proche", () => {
    expect(nearestMode(BAND_HEIGHT + 40, 480)).toBe("band");
    expect(nearestMode(400, 480)).toBe("tracks");
  });
});
