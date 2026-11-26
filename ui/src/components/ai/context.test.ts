import { beforeAll, describe, expect, it } from "vitest";
import type { ContextRef, Marker } from "../../bindings";
import i18n from "../../i18n";
import { clip, project, s, track } from "../../project/fixtures.test-utils";
import { describeRef, mentionCandidates, referencesToSend, refKey, selectionChip } from "./context";
import { domRef } from "./pick/picker";

beforeAll(async () => {
  await i18n.changeLanguage("fr");
});

const marker: Marker = {
  id: "intro",
  time: 0,
  duration: s(8),
  label: "Intro",
  color: "blue",
  author: null,
  resolved: false,
};

function scene() {
  const video = clip("c1", "m", 12, 52);
  const audio = { ...clip("c1.a", "m", 12, 52), link: "l1" };
  const linked = { ...video, link: "l1" };
  const p = project([
    track("v1", "video", [linked, clip("c2", "m", 70, 5)]),
    track("a1", "audio", [audio]),
  ]);
  const sequence = p.sequences[0];
  if (sequence) sequence.markers = [marker];
  return p;
}

describe("puces de contexte de l'agent", () => {
  it("chaque type d'élément pointable a une étiquette lisible", () => {
    const p = scene();
    const cases: [ContextRef, string][] = [
      [{ kind: "clip", clip: "c1" }, "Clip · interview.mp4 · 0:12 → 1:04"],
      [{ kind: "track", track: "v1" }, "Piste · v1"],
      [
        { kind: "keyframe", clip: "c1", prop: "scale", time: s(2) },
        "Keyframe · Échelle · interview.mp4 · 0:14",
      ],
      [{ kind: "marker", marker: "intro" }, "Marqueur · Intro · 0:00 → 0:08"],
      [{ kind: "range", start: s(5), end: s(65) }, "Plage · 0:05 → 1:05"],
      [{ kind: "layer", clip: "c2" }, "Calque · interview.mp4 · 1:10 → 1:15"],
      [{ kind: "property", clip: "c1", prop: "opacity" }, "Propriété · Opacité · interview.mp4"],
      [{ kind: "media", media: "m" }, "Média · interview.mp4"],
    ];
    for (const [ref, label] of cases) expect(describeRef(ref, p)).toBe(label);
  });

  it("la clé d'une référence ne dépend pas de l'ordre de ses champs", () => {
    const a: ContextRef = { kind: "keyframe", clip: "c", prop: "scale", time: 3 };
    const b = { time: 3, prop: "scale", clip: "c", kind: "keyframe" } as ContextRef;
    expect(refKey(a)).toBe(refKey(b));
    expect(refKey({ kind: "clip", clip: "x" })).not.toBe(refKey({ kind: "layer", clip: "x" }));
  });

  it("la sélection est proposée d'office, un clip lié (vidéo + son) compte une fois", () => {
    const p = scene();
    const chip = selectionChip({ clips: ["c1", "c1.a", "c2"], marker: null, media: [] }, p);
    expect(chip?.refs).toEqual([
      { kind: "clip", clip: "c1" },
      { kind: "clip", clip: "c2" },
    ]);
    expect(chip?.label).toBe("2 clips sélectionnés");
    expect(selectionChip({ clips: [], marker: null, media: [] }, p)).toBeNull();
  });

  it("les références envoyées réunissent puces et sélection, sans doublon", () => {
    const p = scene();
    const selection = selectionChip({ clips: ["c2"], marker: null, media: [] }, p);
    const refs = referencesToSend(
      [
        { key: "a", refs: [{ kind: "clip", clip: "c2" }], label: "" },
        { key: "b", refs: [{ kind: "marker", marker: "intro" }], label: "" },
      ],
      selection,
    );
    expect(refs).toEqual([
      { kind: "clip", clip: "c2" },
      { kind: "marker", marker: "intro" },
    ]);
  });

  it("une mention @ propose clips, pistes et marqueurs dont le nom contient le texte", () => {
    const labels = mentionCandidates("intro", scene()).map((c) => c.label);
    expect(labels).toEqual(["Marqueur · Intro · 0:00 → 0:08"]);
    expect(mentionCandidates("interview", scene()).length).toBe(3);
  });

  it("un élément du DOM marqué donne sa référence typée", () => {
    const element = {
      getAttribute: () => JSON.stringify({ kind: "property", clip: "c1", prop: "scale" }),
    } as unknown as Element;
    expect(domRef(element)).toEqual({ kind: "property", clip: "c1", prop: "scale" });
    const broken = { getAttribute: () => "{pas du json" } as unknown as Element;
    expect(domRef(broken)).toBeNull();
  });
});
