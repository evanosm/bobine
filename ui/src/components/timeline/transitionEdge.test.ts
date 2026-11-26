import { describe, expect, it } from "vitest";
import type { Clip, Track, Transition } from "../../bindings";
import { FLICKS_PER_SECOND } from "../../time";
import {
  hitTransitionEdge,
  layoutRows,
  transitionDurationAt,
  transitionMaxSeconds,
  type View,
} from "./geometry";
import {
  moveTransitionEdge,
  startTransitionEdge,
  transitionEdgeCommands,
  transitionTip,
} from "./transitionEdge";

const s = (seconds: number) => seconds * FLICKS_PER_SECOND;
const fps = { num: 30, den: 1 };
const view: View = { pxPerSecond: 100, scrollX: 0, scrollY: 0 };

function clip(id: string, start: number, duration: number): Clip {
  return {
    id,
    source: { type: "media", id: "m" },
    link: null,
    timeline_start: s(start),
    source_in: 0,
    duration: s(duration),
    enabled: true,
    audio_stream: 0,
    props: {
      volume_db: { type: "static", value: 0 },
      opacity: { type: "static", value: 1 },
      transform: {
        position: { type: "static", value: { x: 0, y: 0 } },
        scale: { type: "static", value: 1 },
        rotation: { type: "static", value: 0 },
      },
    },
  };
}

function transition(id: string, from: string, to: string, seconds: number): Transition {
  return {
    id,
    from,
    to,
    kind: "crossfade",
    duration: s(seconds),
    direction: "left",
    easing: { type: "ease_in_out" },
  };
}

/** a [0, 4 s] | b [4, 6 s] | c [6, 10 s] ; fondu de 1 s sur la coupe a|b. */
function track(transitions: Transition[] = [transition("t1", "a", "b", 1)]): Track {
  return {
    id: "v1",
    kind: "video",
    name: "V1",
    muted: false,
    solo: false,
    locked: false,
    clips: [clip("a", 0, 4), clip("b", 4, 2), clip("c", 6, 4)],
    transitions,
  };
}

function rows(t: Track) {
  return layoutRows(
    {
      id: "s",
      name: "S",
      width: 1920,
      height: 1080,
      fps,
      sample_rate: 48000,
      auto_settings: false,
      tracks: [t],
      markers: [],
    },
    {},
  );
}

describe("durée d'une transition par ses bords", () => {
  // La piste vidéo fait 60 px : la bande des transitions est entre 15 et 45 px.
  const y = 30;

  it("les bords d'une transition se prennent à quelques pixels près, le corps reste cliquable", () => {
    const r = rows(track());
    // Fondu de 1 s centré sur 4 s : de 350 à 450 px.
    expect(hitTransitionEdge(r, view, 348, y)).toMatchObject({ id: "t1", edge: "start" });
    expect(hitTransitionEdge(r, view, 453, y)).toMatchObject({ id: "t1", edge: "end" });
    expect(hitTransitionEdge(r, view, 400, y)).toBeNull();
    // Hors de la bande du milieu de la piste : un trim ou un déplacement de clip.
    expect(hitTransitionEdge(r, view, 350, 5)).toBeNull();
  });

  it("une transition étroite ne se prend par ses bords que de l'extérieur", () => {
    const r = rows(track([transition("t1", "a", "b", 0.1)]));
    // 10 px de large (395 à 405) : l'intérieur sert à la sélectionner.
    expect(hitTransitionEdge(r, view, 397, y)).toBeNull();
    expect(hitTransitionEdge(r, view, 392, y)).toMatchObject({ edge: "start" });
    expect(hitTransitionEdge(r, view, 408, y)).toMatchObject({ edge: "end" });
  });

  it("une piste verrouillée ne laisse pas régler ses transitions", () => {
    const locked = { ...track(), locked: true };
    expect(hitTransitionEdge(rows(locked), view, 350, y)).toBeNull();
  });

  it("la durée vaut deux fois la distance du bord à la coupe, en images entières", () => {
    expect(transitionDurationAt(4, "end", 4.75, fps, 10)).toBeCloseTo(1.5);
    expect(transitionDurationAt(4, "start", 3.25, fps, 10)).toBeCloseTo(1.5);
    // 0,51 s demandée : arrondie à 15 images.
    expect(transitionDurationAt(4, "end", 4.255, fps, 10)).toBeCloseTo(15 / 30);
  });

  it("la durée reste entre une image et le plus long que les clips permettent", () => {
    expect(transitionDurationAt(4, "end", 3, fps, 10)).toBeCloseTo(1 / 30);
    expect(transitionDurationAt(4, "end", 9, fps, 3)).toBeCloseTo(3);
  });

  it("le plus long : chaque moitié reste dans son clip, moins l'autre transition du clip", () => {
    const t = track();
    // a fait 4 s, b 2 s : 4 s au plus.
    expect(transitionMaxSeconds(t, transition("t1", "a", "b", 1))).toBeCloseTo(4);
    // Un fondu de 1 s sur b|c prend déjà 0,5 s à la fin de b : 3 s au plus.
    const both = track([transition("t1", "a", "b", 1), transition("t2", "b", "c", 1)]);
    expect(transitionMaxSeconds(both, transition("t1", "a", "b", 1))).toBeCloseTo(3);
  });

  it("glisser le bord droit allonge la transition des deux côtés de la coupe", () => {
    const d = startTransitionEdge(track(), "t1", "end", 450);
    expect(d).not.toBeNull();
    if (!d) return;
    // Bord droit tiré de 450 à 500 px (5 s) : 2 s centrées sur 4 s.
    expect(moveTransitionEdge(d, 500, 5, fps)).toBeCloseTo(2);
    expect(transitionEdgeCommands(d)).toEqual([
      {
        type: "SetTransitionParams",
        transition: "t1",
        kind: null,
        duration: s(2),
        direction: null,
        easing: null,
      },
    ]);
  });

  it("un clic sans glisser ou un retour à la durée de départ n'écrit rien dans l'historique", () => {
    const d = startTransitionEdge(track(), "t1", "start", 350);
    if (!d) throw new Error("geste attendu");
    moveTransitionEdge(d, 350.5, 3.505, fps);
    expect(transitionEdgeCommands(d)).toEqual([]);
    moveTransitionEdge(d, 300, 3, fps);
    moveTransitionEdge(d, 350, 3.5, fps);
    expect(transitionEdgeCommands(d)).toEqual([]);
  });
});

describe("infobulle du geste", () => {
  it("dit la durée en secondes et en images, à la virgule française", async () => {
    const i18n = (await import("../../i18n")).default;
    await i18n.changeLanguage("fr");
    expect(transitionTip(1.5, fps)).toBe("Transition de 1,50 s · 45 images");
  });
});
