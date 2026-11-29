import { describe, expect, it } from "vitest";
import { MAX_THUMB_FRAMES } from "../../project/effectThumbs";
import { clip, project, track } from "../../project/fixtures.test-utils";
import { activeSequence } from "../../project/useProject";
import { frameToFlicks } from "../../time";
import { animatedTimes, TEXT_CATEGORIES, TEXT_TILES, textThumbPlan } from "./textTiles";

const fps = { num: 30, den: 1 };

describe("tiroir Texte (Scène 0.6.1)", () => {
  it("range titres, sous-titres, titres animés et formes, chaque vignette une seule fois", () => {
    const ids = TEXT_CATEGORIES.flatMap((category) => TEXT_TILES[category].map((t) => t.id));
    expect(new Set(ids).size).toBe(ids.length);
    for (const category of TEXT_CATEGORIES) expect(TEXT_TILES[category].length).toBeGreaterThan(0);
    expect(TEXT_TILES.subtitles.map((t) => t.id)).toEqual(["text:subtitle", "text:caption"]);
  });

  it("un titre animé montre d'abord l'image posée, puis son entrée depuis le début", () => {
    const times = animatedTimes(60, { fps });
    expect(times[0]).toBe(frameToFlicks(60 + 36, fps));
    expect(times[1]).toBe(frameToFlicks(60, fps));
    expect(times[2]).toBe(frameToFlicks(61, fps));
    expect(times).toHaveLength(37);
  });

  it("à 60 i/s, la bande d'un titre animé ne dépasse pas les images que le moteur rend", () => {
    // Le moteur rendait 32 images quand l'UI en comptait 73 : bande étirée, jouée trop vite.
    const times = animatedTimes(0, { fps: { num: 60, den: 1 } });
    expect(times).toHaveLength(MAX_THUMB_FRAMES);
  });

  it("chaque vignette est rendue sur l'image sous la tête de lecture, avec les commandes d'un clic", () => {
    const p = project([track("v1", "video", [clip("a", "m", 0, 4)]), track("a1", "audio")]);
    const sequence = activeSequence(p);
    if (!sequence) throw new Error("séquence");
    const plan = textThumbPlan(TEXT_TILES.titles, p, sequence, 2);
    expect(plan?.key).toBe("60");
    expect(plan?.thumbs.map((t) => t.id)).toEqual(TEXT_TILES.titles.map((t) => t.id));
    const title = plan?.thumbs.find((t) => t.id === "text:title");
    expect(title?.variant.times).toEqual([frameToFlicks(60, fps)]);
    expect(title?.variant.commands.some((c) => c.type === "AddTextClip")).toBe(true);
    expect(title?.durationMs).toBeUndefined();
  });

  it("un titre animé est posé ET animé, en boucle de 1,2 s à 30 i/s (une image par image)", () => {
    const p = project();
    const sequence = activeSequence(p);
    if (!sequence) throw new Error("séquence");
    const [first] = textThumbPlan(TEXT_TILES.animated, p, sequence, 0)?.thumbs ?? [];
    expect(first?.variant.commands.map((c) => c.type)).toContain("SetTextAnimators");
    expect(first?.variant.times).toHaveLength(37);
    expect(first?.durationMs).toBeUndefined();
  });
});

describe("vignettes sans le montage derrière (hotfix 2026-11-29)", () => {
  it("masque les pistes vidéo de la copie : le titre se voit seul", () => {
    const p = project([track("v1", "video", [clip("a", "m", 0, 4)]), track("a1", "audio")]);
    const sequence = activeSequence(p);
    if (!sequence) throw new Error("séquence");
    const plan = textThumbPlan(TEXT_TILES.titles, p, sequence, 2);
    const title = plan?.thumbs.find((t) => t.id === "text:title");
    expect(title?.variant.commands[0]).toEqual({ type: "SetTrackState", track: "v1", muted: true });
    // La piste audio n'est jamais touchée.
    expect(
      title?.variant.commands.some((c) => c.type === "SetTrackState" && c.track === "a1"),
    ).toBe(false);
  });

  it("ne masque jamais la piste où le titre est posé", () => {
    const p = project([track("v1", "video"), track("a1", "audio")]);
    const sequence = activeSequence(p);
    if (!sequence) throw new Error("séquence");
    const plan = textThumbPlan(TEXT_TILES.titles, p, sequence, 2);
    const title = plan?.thumbs.find((t) => t.id === "text:title");
    const placedOn = title?.variant.commands.flatMap((c) =>
      c.type === "AddTextClip" && typeof c.track === "string" ? [c.track] : [],
    );
    const hidden = title?.variant.commands.flatMap((c) =>
      c.type === "SetTrackState" ? [c.track] : [],
    );
    for (const track of placedOn ?? []) expect(hidden).not.toContain(track);
  });
});
