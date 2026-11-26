import { describe, expect, it } from "vitest";
import type { Clip, Track } from "../../bindings";
import { FLICKS_PER_SECOND } from "../../time";
import { type AppliedRow, appliedRows, type RowSource, splitAnimation } from "./appliedRows";

const S = FLICKS_PER_SECOND;
const still = <T>(value: T) => ({ type: "static" as const, value });
const keys = (...list: [number, unknown][]) => ({
  type: "keyframed" as const,
  value: list.map(([time, value]) => ({ time: time * S, value, easing: { type: "linear" } })),
});

type Props = Record<string, unknown>;

/** Un clip de 6 s sans rien d'appliqué ; `props` remplace ce qu'on veut. */
function clip(id: string, props: Props = {}, source: Props = { type: "media", id: "m" }): Clip {
  const { transform, ...rest } = props as { transform?: Props };
  return {
    id,
    source,
    timeline_start: 0,
    duration: 6 * S,
    props: {
      volume_db: still(0),
      opacity: still(1),
      transform: {
        position: still({ x: 0, y: 0 }),
        scale: still(1),
        scale_xy: still({ x: 1, y: 1 }),
        rotation: still(0),
        ...transform,
      },
      fade_in: null,
      fade_out: null,
      speed: { type: "constant", rate: 1 },
      ...rest,
    },
  } as unknown as Clip;
}

function source(c: Clip, kind: Track["kind"] = "video"): RowSource {
  const track = { id: `t-${kind}`, kind, clips: [c] } as unknown as Track;
  return { clip: c, track };
}

const opts = { single: true, pinned: [] as never[] };
const kinds = (rows: AppliedRow[]) => rows.map((r) => r.kind);

describe("pile « Appliqué »", () => {
  it("un clip sans rien d'appliqué n'a aucune ligne", () => {
    expect(appliedRows([source(clip("v"))], opts)).toEqual([]);
  });

  it("un zoom lent du début à la fin est une animation libre « Taille · 2 points »", () => {
    const c = clip("v", { transform: { scale: keys([0, 1], [6, 1.15]) } });
    const rows = appliedRows([source(c)], opts);
    expect(rows).toEqual([
      expect.objectContaining({ kind: "motion", prop: "scale", points: 2, id: "motion.scale:v" }),
    ]);
  });

  it("un fondu en keyframes au début est une entrée, à la fin une sortie", () => {
    const c = clip("v", { opacity: keys([0, 0], [0.5, 1], [5.4, 1], [6, 0]) });
    const rows = appliedRows([source(c)], opts);
    expect(kinds(rows)).toEqual(["entry", "exit"]);
    expect(rows[0]).toMatchObject({ seconds: 0.5 });
    const exit = rows[1];
    expect(exit?.kind === "exit" ? exit.seconds : 0).toBeCloseTo(0.6);
  });

  it("une propriété qui a aussi des points au milieu n'est pas une entrée", () => {
    const c = clip("v", { opacity: keys([0, 0], [0.5, 1], [3, 0.5]) });
    expect(splitAnimation(c)).toEqual({ entry: 0, exit: 0, free: ["opacity"] });
  });

  it("vitesse : rien à 100 %, une ligne si elle change", () => {
    expect(appliedRows([source(clip("v"))], opts)).toEqual([]);
    const fast = clip("v", { speed: { type: "constant", rate: 2 } });
    expect(appliedRows([source(fast)], opts)[0]).toMatchObject({ kind: "speed", rate: 2 });
  });

  it("les fondus d'un clip audio sont une ligne de fondus audio", () => {
    const c = clip("a", { fade_in: { duration: S, curve: "linear" } });
    expect(appliedRows([source(c, "audio")], opts)[0]).toMatchObject({
      kind: "fade",
      fadeIn: 1,
      fadeOut: 0,
      audio: true,
    });
  });

  it("un volume animé est une ligne ; un volume fixe reste dans le bloc Son", () => {
    const fixed = clip("a", { volume_db: still(-6) });
    expect(appliedRows([source(fixed, "audio")], opts)).toEqual([]);
    const animated = clip("a", { volume_db: keys([0, 0], [2, -12], [4, 0]) });
    expect(appliedRows([source(animated, "audio")], opts)[0]).toMatchObject({
      kind: "motion",
      prop: "volume_db",
      points: 3,
    });
  });

  it("ordre : animation, vitesse, fondus", () => {
    const c = clip("v", {
      fade_out: { duration: S, curve: "linear" },
      speed: { type: "constant", rate: 2 },
      transform: { rotation: keys([0, 0], [6, 90]) },
    });
    expect(kinds(appliedRows([source(c)], opts))).toEqual(["motion", "speed", "fade"]);
  });
});

describe("pile « Appliqué » en sélection multiple", () => {
  const multi = { ...opts, single: false };

  it("ne garde que ce que tous les clips ont, en une ligne qui les vise tous", () => {
    const a = clip("a", {
      fade_in: { duration: S, curve: "linear" },
      speed: { type: "constant", rate: 2 },
    });
    const b = clip("b", { fade_in: { duration: S, curve: "linear" } });
    const rows = appliedRows([source(a), source(b)], multi);
    expect(rows).toHaveLength(1);
    expect(rows[0]).toMatchObject({ kind: "fade", clips: ["a", "b"] });
  });

  it("une vidéo et son son liés gardent les lignes des deux clips", () => {
    const v = clip("v", { speed: { type: "constant", rate: 2 } });
    const a = clip("a", { fade_in: { duration: S, curve: "linear" } });
    expect(kinds(appliedRows([source(v), source(a, "audio")], opts))).toEqual(["speed", "fade"]);
  });
});

describe("lignes demandées sans rien appliquer", () => {
  it("une ligne demandée apparaît en attente, sans rien changer au clip", () => {
    const rows = appliedRows([source(clip("v"))], { ...opts, pinned: ["fade", "speed"] });
    expect(rows.map((r) => [r.kind, r.pending, r.id])).toEqual([
      ["fade", true, "fade:v"],
      ["speed", true, "speed:v"],
    ]);
  });

  it("elle cède la place à la vraie ligne dès que le réglage est appliqué", () => {
    const c = clip("v", { fade_in: { duration: S, curve: "linear" } });
    const rows = appliedRows([source(c)], { ...opts, pinned: ["fade"] });
    expect(rows).toEqual([expect.objectContaining({ kind: "fade", pending: false, id: "fade:v" })]);
  });

  it("un clip qui n'accepte pas le réglage ne le montre pas", () => {
    const text = clip("t", {}, { type: "text", text: "Salut" });
    expect(appliedRows([source(text)], { ...opts, pinned: ["speed"] })).toEqual([]);
  });
});
