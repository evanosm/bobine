import { describe, expect, it } from "vitest";
import type { Clip, Sequence } from "../bindings";
import { FLICKS_PER_SECOND, frameToFlicks } from "../time";
import { EFFECT_TILES, LOOK_TILES } from "./effects";
import {
  LOOP_FRAMES,
  latestOnly,
  presetThumbId,
  presetThumbPlan,
  thumbSource,
  thumbVariants,
} from "./effectThumbs";

const second = FLICKS_PER_SECOND;
const fps = { num: 25, den: 1 };

function clip(id: string, start: number, duration: number, type = "media"): Clip {
  return {
    id,
    source: { type, id: "m" },
    timeline_start: start * second,
    duration: duration * second,
  } as unknown as Clip;
}

/** V1 : a (0 à 4 s), b (4 à 8 s) ; V2 : titre (2 à 3 s) ; A1 : son (0 à 8 s). */
const sequence = {
  fps,
  tracks: [
    { id: "v1", kind: "video", clips: [clip("a", 0, 4), clip("b", 4, 4)] },
    { id: "v2", kind: "video", clips: [clip("title", 2, 1, "text"), clip("nul", 5, 2, "null")] },
    { id: "a1", kind: "audio", clips: [clip("sound", 0, 8)] },
  ],
} as unknown as Sequence;

const ids = (clips: Clip[]) => clips.map((c) => c.id);

describe("image des vignettes Effets", () => {
  it("un clip sélectionné sous la tête de lecture : son image à la tête", () => {
    const source = thumbSource(sequence, ["b"], 5);
    expect(source && ids(source.clips)).toEqual(["b"]);
    expect(source?.frame).toBe(125);
  });

  it("un clip sélectionné loin de la tête de lecture : son image du milieu", () => {
    const source = thumbSource(sequence, ["b"], 1);
    expect(source && ids(source.clips)).toEqual(["b"]);
    // 4 à 8 s : images 100 à 199, milieu 149.
    expect(source?.frame).toBe(149);
  });

  it("sans sélection : l'image composée sous la tête, l'effet sur chaque clip vidéo visible", () => {
    const source = thumbSource(sequence, [], 2.4);
    expect(source && ids(source.clips)).toEqual(["a", "title"]);
    expect(source?.frame).toBe(60);
  });

  it("un son ou un nul sélectionné ne compte pas : retour à l'image composée", () => {
    const source = thumbSource(sequence, ["sound", "nul"], 6);
    expect(source && ids(source.clips)).toEqual(["b"]);
  });

  it("rien à l'image (séquence vide ou tête après la fin) : vignette neutre", () => {
    expect(thumbSource(sequence, [], 9)).toBeNull();
    const empty = { fps, tracks: [] } as unknown as Sequence;
    expect(thumbSource(empty, [], 0)).toBeNull();
  });

  it("un effet d'image : une seule image, à l'instant choisi, posé sur la copie", () => {
    const source = { clips: [clip("a", 0, 4)], frame: 50 };
    const blur = EFFECT_TILES.find((t) => t.kind === "gaussian_blur");
    const mono = LOOK_TILES.find((t) => t.preset === "mono");
    if (!blur || !mono) throw new Error("vignettes absentes");
    const [first, second] = thumbVariants([blur, mono], source, sequence);
    expect(first?.times).toEqual([frameToFlicks(50, fps)]);
    expect(first?.commands).toMatchObject([
      { type: "AddEffect", kind: "gaussian_blur", clips: ["a"] },
    ]);
    expect(second?.commands).toMatchObject([{ type: "AddEffect", kind: "filter", preset: "mono" }]);
  });

  it("un mouvement : une courte boucle dans le clip, qui commence à l'image la plus parlante", () => {
    // Tête à 3,9 s, presque à la fin du clip a (0 à 4 s) : la boucle recule pour y tenir.
    const source = { clips: [clip("a", 0, 4)], frame: 97 };
    const tiles = EFFECT_TILES.filter((t) => ["punch_in", "flash", "shake"].includes(t.kind));
    const variants = thumbVariants(tiles, source, sequence);
    const start = 100 - LOOP_FRAMES;
    for (const variant of variants) {
      expect(variant.times).toHaveLength(LOOP_FRAMES);
      const frames = variant.times.map((t) => Math.round((t * fps.num) / (fps.den * second)));
      expect(Math.min(...frames)).toBe(start);
      expect(Math.max(...frames)).toBe(99);
    }
    const byKind = (kind: string) => variants[tiles.findIndex((t) => t.kind === kind)];
    const [punch, flash, shake] = [byKind("punch_in"), byKind("flash"), byKind("shake")];
    // Zoom : au plus fort (2 images d'attente + 6 de montée) ; il part 2 images après le début.
    expect(punch?.times[0]).toBe(frameToFlicks(start + 8, fps));
    expect(punch?.commands).toMatchObject([{ type: "PunchIn", at: frameToFlicks(start + 2, fps) }]);
    // Flash : décalé dans la boucle, montré à moitié.
    expect(flash?.commands[1]).toMatchObject({ type: "SetEffect", params: { offset: start + 2 } });
    expect(flash?.times[0]).toBe(frameToFlicks(start + 3, fps));
    expect(shake?.times[0]).toBe(frameToFlicks(start, fps));
  });
});

describe("rendu périmé", () => {
  /** Un rendu qu'on termine à la main. */
  function deferred() {
    const pending: ((value: string) => void)[] = [];
    const render = (_: number) =>
      new Promise<string | null>((resolve) => {
        pending.push(resolve);
      });
    return { render, pending };
  }

  it("une réponse arrivée après une demande plus récente est abandonnée", async () => {
    const { render, pending } = deferred();
    const sheet = latestOnly(render);
    const older = sheet.run(1);
    const newer = sheet.run(2);
    pending[1]?.("nouvelle");
    pending[0]?.("ancienne");
    expect(await newer).toBe("nouvelle");
    expect(await older).toBeNull();
  });

  it("annuler périme la demande en cours ; un refus du moteur ne casse rien", async () => {
    const { render, pending } = deferred();
    const sheet = latestOnly(render);
    const running = sheet.run(1);
    sheet.cancel();
    pending[0]?.("trop tard");
    expect(await running).toBeNull();
    const failing = latestOnly((_: number) => Promise.reject(new Error("no GPU")));
    expect(await failing.run(1)).toBeNull();
  });
});

describe("vignettes des préréglages d'effets (Inspector)", () => {
  const a = sequence.tracks[0]?.clips[0] as Clip;
  const owner = { type: "clip" as const, clip: a };

  it("chaque préréglage est posé sur l'effet déjà dans la pile, à l'image sous la tête", () => {
    const plan = presetThumbPlan(
      owner,
      [{ id: "fx", presets: ["soft", "strong"] }],
      sequence,
      ["a"],
      1,
    );
    expect(plan?.thumbs.map((t) => t.id)).toEqual([
      presetThumbId("fx", "soft"),
      presetThumbId("fx", "strong"),
    ]);
    expect(plan?.thumbs[1]?.variant).toEqual({
      commands: [{ type: "ApplyEffectPreset", clips: ["a"], effect: "fx", preset: "strong" }],
      times: [frameToFlicks(25, fps)],
    });
  });

  it("rien d'ouvert ou rien à l'image : pas de planche", () => {
    expect(presetThumbPlan(owner, [], sequence, ["a"], 1)).toBeNull();
    expect(presetThumbPlan(owner, [{ id: "fx", presets: ["soft"] }], sequence, [], 20)).toBeNull();
  });
});
