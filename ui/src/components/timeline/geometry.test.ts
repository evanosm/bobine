import { describe, expect, it } from "vitest";
import type { Clip, Marker, MarkerAnchor, Sequence, Track } from "../../bindings";
import { FLICKS_PER_SECOND } from "../../time";
import {
  CUE_INSET,
  clipDetail,
  clipMarkerTimes,
  DEFAULT_TRACK_HEIGHT,
  editPointAt,
  fitView,
  GROUP_ICON_SIZE,
  groupIconRect,
  hitChevron,
  hitClip,
  hitGroupIcon,
  hitLane,
  hitVolumeLine,
  keysInRect,
  LANE_HEIGHT,
  LANE_MARKER_GRAB,
  laneMarkerAt,
  layoutRows,
  MIN_TRACK_HEIGHT,
  rowsHeight,
  rulerStep,
  snapOffset,
  snapTargets,
  TALL_TRACK_HEIGHT,
  timeToX,
  type View,
  volumeToY,
  xToTime,
  zoomAnchor,
  zoomAround,
} from "./geometry";

const s = (seconds: number) => seconds * FLICKS_PER_SECOND;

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

function track(id: string, kind: "video" | "audio", clips: Clip[] = []): Track {
  return { id, kind, name: id, muted: false, solo: false, locked: false, clips };
}

function sequence(tracks: Track[]): Sequence {
  return {
    id: "s",
    name: "S",
    width: 1920,
    height: 1080,
    fps: { num: 30, den: 1 },
    sample_rate: 48000,
    auto_settings: false,
    tracks,
    markers: [],
  };
}

const view: View = { pxPerSecond: 100, scrollX: 0, scrollY: 0 };

describe("géométrie de la timeline", () => {
  it("les pistes vidéo passent au-dessus des pistes audio", () => {
    const rows = layoutRows(sequence([track("a1", "audio"), track("v1", "video")]), {});
    expect(rows.map((r) => r.track.id)).toEqual(["v1", "a1"]);
    expect(rows[1]?.top).toBe(DEFAULT_TRACK_HEIGHT.video);
  });

  it("temps et pixels se convertissent dans les deux sens", () => {
    const scrolled = { ...view, scrollX: 2 };
    expect(timeToX(3, scrolled)).toBe(100);
    expect(xToTime(100, scrolled)).toBe(3);
  });

  it("un clip se prend par ses bords ou par son corps", () => {
    const rows = layoutRows(sequence([track("v1", "video", [clip("a", 1, 2)])]), {});
    expect(hitClip(rows, view, 102, 10)?.zone).toBe("start");
    expect(hitClip(rows, view, 200, 10)?.zone).toBe("body");
    expect(hitClip(rows, view, 298, 10)?.zone).toBe("end");
    expect(hitClip(rows, view, 400, 10)).toBeNull();
  });

  it("un plan court se rogne sans zoomer, son centre reste le corps", () => {
    // 0,2 s à 100 px/s : 20 px de large, bords de 5 px.
    const rows = layoutRows(sequence([track("v1", "video", [clip("a", 1, 0.2)])]), {});
    expect(hitClip(rows, view, 102, 10)?.zone).toBe("start");
    expect(hitClip(rows, view, 110, 10)?.zone).toBe("body");
    expect(hitClip(rows, view, 118, 10)?.zone).toBe("end");
  });

  it("la zone d'un bord ne déborde que d'une demi-zone, et seulement sur une place libre", () => {
    const rows = layoutRows(
      sequence([track("v1", "video", [clip("a", 1, 2), clip("b", 3.05, 1)])]),
      {},
    );
    // Avant « a », place libre : 4 px dehors se prennent, 8 px non (rectangle possible).
    expect(hitClip(rows, view, 96, 10)?.zone).toBe("start");
    expect(hitClip(rows, view, 92, 10)).toBeNull();
    // Entre « a » et « b », 5 px de vide seulement : pas de débordement.
    expect(hitClip(rows, view, 302, 10)).toBeNull();
  });

  it("entre deux clips collés, le bord le plus proche gagne", () => {
    const rows = layoutRows(
      sequence([track("v1", "video", [clip("a", 0, 2), clip("b", 2, 2)])]),
      {},
    );
    expect(hitClip(rows, view, 198, 10)?.clip.id).toBe("a");
    expect(hitClip(rows, view, 203, 10)?.clip.id).toBe("b");
  });

  it("l'outil Roll trouve le point de montage entre deux clips collés", () => {
    const rows = layoutRows(
      sequence([track("v1", "video", [clip("a", 0, 2), clip("b", 2, 2)])]),
      {},
    );
    const row = rows[0];
    expect(row && editPointAt(row, view, 201)?.left.id).toBe("a");
    expect(row && editPointAt(row, view, 150)).toBeNull();
  });

  it("le magnétisme attire le bord le plus proche dans un rayon de 8 px", () => {
    const snap = snapOffset([1.05], [1], view);
    expect(snap?.target).toBe(1);
    expect(snap?.offset).toBeCloseTo(-0.05);
    expect(snapOffset([1.2], [1], view)).toBeNull();
  });

  it("un clip glissé s'aimante aux marqueurs des autres, jamais aux siens (2026-11-26)", () => {
    const seq = sequence([track("v1", "video", [clip("a", 0, 2), clip("b", 4, 2)])]);
    const mark = (id: string, at: number, anchor: MarkerAnchor): Marker => ({
      id,
      time: s(at),
      duration: 0,
      label: "",
      color: "yellow",
      author: null,
      resolved: false,
      anchor,
    });
    seq.markers = [
      mark("on-a", 1, { kind: "clip", clip: "a", source_time: s(1) }),
      mark("on-b", 5, { kind: "clip", clip: "b", source_time: s(1) }),
      mark("ruler", 3, { kind: "sequence" }),
    ];
    const targets = snapTargets(seq, 9, new Set(["a"]));
    expect(targets).toContain(5);
    expect(targets).toContain(3);
    expect(targets).not.toContain(1);
    expect(clipMarkerTimes(seq, new Set(["a"]))).toEqual([1]);
  });

  it("la pastille d'un marqueur de clip se saisit en bas de sa piste seulement", () => {
    const seq = sequence([track("v1", "video", [clip("a", 0, 2)])]);
    seq.markers = [
      {
        id: "m",
        time: s(1),
        duration: 0,
        label: "",
        color: "yellow",
        author: null,
        resolved: false,
        anchor: { kind: "clip", clip: "a", source_time: s(1) },
      },
    ];
    const rows = layoutRows(seq, {});
    const bottom = rows[0] ? rows[0].top + rows[0].height : 0;
    expect(laneMarkerAt(seq, rows, view, 101, bottom - CUE_INSET)?.id).toBe("m");
    expect(laneMarkerAt(seq, rows, view, 101, bottom - LANE_MARKER_GRAB - 4)).toBeNull();
    expect(laneMarkerAt(seq, rows, view, 150, bottom - CUE_INSET)).toBeNull();
  });

  it("zoomer garde le temps sous le pointeur au même endroit", () => {
    const zoomed = zoomAround(view, 2, 300);
    expect(xToTime(300, zoomed)).toBeCloseTo(xToTime(300, view));
  });

  it("ajuster à la fenêtre fait tenir toute la séquence", () => {
    const fitted = fitView(view, 60, 1200);
    expect(timeToX(60, fitted)).toBeLessThanOrEqual(1200);
  });

  it("la règle espace ses graduations d'au moins 90 px", () => {
    expect(rulerStep(100, 1 / 30)).toBe(1);
    expect(rulerStep(3000, 1 / 30) * 3000).toBeGreaterThanOrEqual(90);
  });

  it("le zoom se centre sur la tête de lecture quand elle est visible, sinon sur le milieu", () => {
    const view = { pxPerSecond: 10, scrollX: 0, scrollY: 0 };
    expect(zoomAnchor(view, 30, 800)).toBe(300);
    expect(zoomAnchor(view, 200, 800)).toBe(400);
    const zoomed = zoomAround(view, 2, zoomAnchor(view, 30, 800));
    // Après le zoom, la tête de lecture est toujours au même endroit à l'écran.
    expect(timeToX(30, zoomed)).toBeCloseTo(300);
  });

  it("plus la piste est haute, plus le clip montre de détail (nom, contenu, keyframes)", () => {
    expect(clipDetail(MIN_TRACK_HEIGHT)).toBe("name");
    expect(clipDetail(DEFAULT_TRACK_HEIGHT.audio)).toBe("content");
    expect(clipDetail(DEFAULT_TRACK_HEIGHT.video)).toBe("content");
    expect(clipDetail(TALL_TRACK_HEIGHT)).toBe("full");
  });

  it("la ligne de volume ne se prend à la souris que sur une piste grande", () => {
    const seq = sequence([track("a1", "audio", [clip("c", 0, 4)])]);
    const lineY = (rows: ReturnType<typeof layoutRows>) => {
      const row = rows[0];
      return row ? volumeToY(0, row.top + 2, row.height - 5) : -1;
    };
    const normal = layoutRows(seq, {});
    expect(hitVolumeLine(normal, view, 100, lineY(normal), () => 0)).toBeNull();
    const tall = layoutRows(seq, { a1: TALL_TRACK_HEIGHT });
    expect(hitVolumeLine(tall, view, 100, lineY(tall), () => 0)?.clip.id).toBe("c");
  });
});

describe("lignes de keyframes (V5)", () => {
  /** Clip de 4 s à 1 s, échelle animée à 1 s et 3 s (locales), position à 2 s. */
  function animated(): Clip {
    const c = clip("c", 1, 4);
    c.props.transform.scale = {
      type: "keyframed",
      value: [
        { time: s(1), value: 1, easing: { type: "ease_in" } },
        { time: s(3), value: 2, easing: { type: "linear" } },
      ],
    };
    c.props.transform.position = {
      type: "keyframed",
      value: [{ time: s(2), value: { x: 0, y: 0 }, easing: { type: "hold" } }],
    };
    return c;
  }
  const seq = () => sequence([track("v1", "video", [animated()]), track("a1", "audio")]);

  it("un clip déplié ajoute une ligne par propriété animée sous sa piste", () => {
    const rows = layoutRows(seq(), {}, new Set(["c"]));
    expect(rows[0]?.lanes).toEqual(["position", "scale"]);
    expect(rows[1]?.top).toBe(DEFAULT_TRACK_HEIGHT.video + 2 * LANE_HEIGHT);
    expect(rowsHeight(rows)).toBe(
      DEFAULT_TRACK_HEIGHT.video + 2 * LANE_HEIGHT + DEFAULT_TRACK_HEIGHT.audio,
    );
    expect(layoutRows(seq(), {}, new Set())[0]?.lanes).toEqual([]);
  });

  it("un masque au tracé animé a sa ligne sous le clip déplié, ses réglages fixes n'en ont pas", () => {
    const c = animated();
    const square = { points: [], closed: true };
    c.props.masks = [
      {
        id: "m1",
        mode: "add",
        path: {
          type: "keyframed",
          value: [
            { time: s(0), value: square, easing: { type: "linear" } },
            { time: s(2), value: square, easing: { type: "linear" } },
          ],
        },
      },
    ];
    const rows = layoutRows(
      sequence([track("v1", "video", [c]), track("a1", "audio")]),
      {},
      new Set(["c"]),
    );
    expect(rows[0]?.lanes).toEqual(["position", "scale", { mask: { mask: "m1", param: "path" } }]);
  });

  it("un paramètre d'effet animé a sa ligne, après les propriétés de base (hotfix 2026-11-29)", () => {
    const c = animated();
    c.props.effects = [
      {
        id: "fx",
        kind: "gaussian_blur",
        enabled: true,
        seed: 0,
        params: {
          radius: {
            type: "keyframed",
            value: [{ time: s(1), value: 4, easing: { type: "linear" } }],
          },
        },
        options: {},
      },
    ];
    const rows = layoutRows(
      sequence([track("v1", "video", [c]), track("a1", "audio")]),
      {},
      new Set(["c"]),
    );
    expect(rows[0]?.lanes).toEqual([
      "position",
      "scale",
      { effect: { effect: "fx", param: "radius" } },
    ]);
  });

  it("une keyframe se prend à quelques pixels, le segment entre deux keyframes ailleurs", () => {
    const expanded = new Set(["c"]);
    const rows = layoutRows(seq(), {}, expanded);
    const scaleLane = DEFAULT_TRACK_HEIGHT.video + LANE_HEIGHT + LANE_HEIGHT / 2;
    // Keyframe à 1 s locale = 2 s de séquence = 200 px.
    const onKey = hitLane(rows, view, 203, scaleLane, expanded);
    expect(onKey?.key?.time).toBe(s(1));
    const between = hitLane(rows, view, 300, scaleLane, expanded);
    expect(between?.key).toBeNull();
    expect(between?.segment?.time).toBe(s(1));
    expect(hitLane(rows, view, 300, 20, expanded)).toBeNull(); // zone des clips
  });

  it("le chevron se trouve dans le coin supérieur droit d'un clip animé", () => {
    const rows = layoutRows(seq(), {}, new Set());
    expect(hitChevron(rows, view, 490, 6)?.id).toBe("c");
    expect(hitChevron(rows, view, 300, 6)).toBeNull();
    // Piste petite : le clip ne montre que son nom, pas de chevron.
    const small = layoutRows(seq(), { v1: MIN_TRACK_HEIGHT }, new Set());
    expect(hitChevron(small, view, 490, 6)).toBeNull();
  });

  it("un rectangle sélectionne les keyframes des lignes qu'il traverse", () => {
    const expanded = new Set(["c"]);
    const rows = layoutRows(seq(), {}, expanded);
    const found = keysInRect(
      rows,
      view,
      {
        x0: 150,
        x1: 450,
        y0: DEFAULT_TRACK_HEIGHT.video,
        y1: DEFAULT_TRACK_HEIGHT.video + 2 * LANE_HEIGHT,
      },
      expanded,
    );
    expect(found.map((k) => `${k.prop}@${k.time / FLICKS_PER_SECOND}`).sort()).toEqual([
      "position@2",
      "scale@1",
      "scale@3",
    ]);
  });
});

describe("icône de groupe d'un enfant (0.6-G)", () => {
  function grouped() {
    const group = { ...clip("g", 0, 5), source: { type: "group" } } as unknown as Clip;
    const child = clip("a", 0, 3);
    child.props.parent = "g";
    return sequence([
      track("v2", "video", [group]),
      track("v1", "video", [child, clip("b", 3, 2)]),
    ]);
  }

  it("se place en bas à gauche de l'enfant", () => {
    const rows = layoutRows(grouped(), {}, new Set());
    const row = rows[1];
    const child = row?.track.clips[0];
    if (!row || !child) throw new Error("piste absente");
    const rect = groupIconRect(row, child, view);
    expect(rect).toEqual({
      x: 5,
      y: row.top + row.height - 3 - GROUP_ICON_SIZE - 5,
      size: GROUP_ICON_SIZE,
    });
  });

  it("un clic sur l'icône désigne le groupe, ailleurs rien", () => {
    const rows = layoutRows(grouped(), {}, new Set());
    const top = rows[1]?.top ?? 0;
    const y = top + DEFAULT_TRACK_HEIGHT.video - 3 - 5 - GROUP_ICON_SIZE / 2;
    expect(hitGroupIcon(rows, view, 12, y)?.group.id).toBe("g");
    // Clip sans parent, ou au-dessus de l'icône : pas de groupe.
    expect(hitGroupIcon(rows, view, 312, y)).toBeNull();
    expect(hitGroupIcon(rows, view, 12, top + 10)).toBeNull();
  });

  it("disparaît sur une piste trop basse", () => {
    const rows = layoutRows(grouped(), { v1: MIN_TRACK_HEIGHT }, new Set());
    const row = rows[1];
    const child = row?.track.clips[0];
    if (!row || !child) throw new Error("piste absente");
    expect(groupIconRect(row, child, view)).toBeNull();
  });
});
