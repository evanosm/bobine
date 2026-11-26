import { describe, expect, it } from "vitest";
import type { Clip, Command_Deserialize } from "../../bindings";
import { FLICKS_PER_SECOND } from "../../time";
import { previewTimes } from "./animationPreview";
import { previewWindow, replaceAnimationCommands, sideWindow } from "./entryExit";

const S = FLICKS_PER_SECOND;
const fps = { num: 30, den: 1 };
const options = { duration: 0.5, delay: 0.1 };

/** Un clip vidéo de 4 s posé à 10 s, opacité animée comme par un fondu d'entrée de 0,5 s. */
function clip(): Clip {
  return {
    id: "c",
    timeline_start: 10 * S,
    duration: 4 * S,
    source: { type: "media", id: "m" },
    props: {
      opacity: {
        type: "keyframed",
        value: [
          { time: 0, value: 0, easing: { type: "ease_out" } },
          { time: S / 2, value: 0.8, easing: { type: "linear" } },
        ],
      },
      transform: {
        position: { type: "static", value: { x: 0, y: 0 } },
        scale: { type: "static", value: 1 },
        rotation: { type: "static", value: 0 },
      },
    },
  } as unknown as Clip;
}

const removed = (list: Command_Deserialize[]) => list.filter((c) => c.type === "RemoveKeyframe");
const opacityKeys = (list: Command_Deserialize[]) =>
  list.flatMap((c) => (c.type === "SetKeyframe" && c.prop === "opacity" ? [c] : []));

describe("entrée et sortie au clic", () => {
  it("une nouvelle entrée retire l'ancienne de ce côté avant de poser la sienne", () => {
    const list = replaceAnimationCommands(clip(), "slide", "in", fps, options);
    expect(removed(list)).toHaveLength(2);
    expect(list.findIndex((c) => c.type === "SetKeyframe")).toBeGreaterThan(1);
  });

  it("l'entrée posée finit sur la valeur d'avant l'animation, pas sur le 0 du fondu", () => {
    const list = replaceAnimationCommands(clip(), "fade", "in", fps, options);
    expect(opacityKeys(list).at(-1)?.value).toBe(0.8);
  });

  it("une sortie ne touche pas aux keyframes de l'entrée", () => {
    const list = replaceAnimationCommands(clip(), "fade", "out", fps, options);
    expect(removed(list)).toHaveLength(0);
  });

  it("« Aucune » retire seulement", () => {
    const list = replaceAnimationCommands(clip(), "none", "in", fps, options);
    expect(list).toHaveLength(2);
    expect(list.every((c) => c.type === "RemoveKeyframe")).toBe(true);
  });

  it("la plage d'une sortie colle à la fin du clip", () => {
    expect(sideWindow(clip(), "fade", "out", options)).toEqual({ from: 3.5 * S, to: 4 * S });
  });

  it("l'aperçu rejoue la plage animée en secondes de séquence, avec un peu de marge", () => {
    const w = previewWindow(clip(), "fade", "in", options);
    expect(w.start).toBe(10);
    expect(w.end).toBeGreaterThan(10.5);
    expect(w.end).toBeLessThan(10.7);
  });
});

describe("aperçu au survol", () => {
  it("parcourt la plage du début à la fin, un instant par pas de 160 ms au plus", () => {
    const times = previewTimes({ start: 2, end: 3 });
    expect(times[0]).toBe(2);
    expect(times.at(-1)).toBe(3);
    expect(times.length).toBeGreaterThanOrEqual(7);
    expect(times.length).toBeLessThanOrEqual(24);
  });
});
