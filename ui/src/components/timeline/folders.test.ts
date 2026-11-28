import { describe, expect, it } from "vitest";
import type { Clip, Sequence, Track } from "../../bindings";
import { FLICKS_PER_SECOND } from "../../time";
import { buildFolders, foldersToOpen, hiddenTracks, openFolders, setFoldersOpen } from "./folders";
import { hitMiniBar, layoutRows, miniBarRect, type View } from "./geometry";

const s = (seconds: number) => seconds * FLICKS_PER_SECOND;

function clip(id: string, type: string, start: number, duration: number, parent?: string): Clip {
  return {
    id,
    source: type === "media" ? { type, id: "m" } : { type },
    timeline_start: s(start),
    source_in: 0,
    duration: s(duration),
    enabled: true,
    props: parent ? { parent } : {},
  } as unknown as Clip;
}

/**
 * Pistes de haut en bas : a (enfant de inner), b (enfant de inner), inner (groupe, enfant de
 * outer), c (enfant de outer), outer (groupe), mixte (un enfant de outer et un clip libre).
 */
function sequence(): Sequence {
  const tracks = [
    { id: "ta", kind: "video", clips: [clip("a", "media", 0, 2, "inner")] },
    { id: "tb", kind: "video", clips: [clip("b", "shape", 1, 2, "inner")] },
    { id: "tinner", kind: "video", clips: [clip("inner", "group", 0, 3, "outer")] },
    { id: "tc", kind: "video", clips: [clip("c", "text", 3, 1, "outer")] },
    { id: "touter", kind: "video", clips: [clip("outer", "group", 0, 4)] },
    {
      id: "tmixed",
      kind: "video",
      clips: [clip("d", "shape", 0, 1, "outer"), clip("free", "shape", 2, 1)],
    },
    { id: "audio", kind: "audio", clips: [] },
  ] as unknown as Track[];
  return { tracks } as unknown as Sequence;
}

const view: View = { pxPerSecond: 100, scrollX: 0, scrollY: 0 };
const ids = (rows: { track: { id: string } }[]) => rows.map((r) => r.track.id);

describe("dossiers de groupes de la timeline (0.6.1)", () => {
  it("une piste entre dans le dossier de son groupe le plus proche, une piste mixte reste dehors", () => {
    const folders = buildFolders(sequence());
    expect(folders.owner.get("ta")).toBe("tinner");
    expect(folders.owner.get("tb")).toBe("tinner");
    expect(folders.owner.get("tinner")).toBe("touter");
    expect(folders.owner.get("tc")).toBe("touter");
    expect(folders.owner.has("tmixed")).toBe(false);
    expect([...folders.heads].sort()).toEqual(["tinner", "touter"]);
  });

  it("replié par défaut : une seule ligne pour le groupe, la piste mixte visible", () => {
    const seq = sequence();
    const rows = layoutRows(seq, {}, new Set(), { folders: buildFolders(seq), open: new Set() });
    expect(ids(rows)).toEqual(["touter", "tmixed", "audio"]);
    expect(rows[0]?.folder).toBe("closed");
    // Mini-barres : les quatre pistes cachées, sous-dossier compris, dans l'ordre des pistes.
    expect(rows[0]?.minis?.lanes).toBe(4);
    expect(rows[0]?.minis?.bars.map((b) => [b.clip.id, b.lane])).toEqual([
      ["a", 0],
      ["b", 1],
      ["inner", 2],
      ["c", 3],
    ]);
  });

  it("déplier montre les pistes indentées, le sous-dossier reste replié", () => {
    const seq = sequence();
    const folders = buildFolders(seq);
    const rows = layoutRows(seq, {}, new Set(), { folders, open: new Set(["touter"]) });
    expect(ids(rows)).toEqual(["tinner", "tc", "touter", "tmixed", "audio"]);
    const inner = rows.find((r) => r.track.id === "tinner");
    expect(inner?.depth).toBe(1);
    expect(inner?.folder).toBe("closed");
    expect(inner?.minis?.bars.map((b) => b.clip.id)).toEqual(["a", "b"]);
    expect(rows.find((r) => r.track.id === "touter")?.folder).toBe("open");
    const all = layoutRows(seq, {}, new Set(), {
      folders,
      open: new Set(["touter", "tinner"]),
    });
    expect(all.find((r) => r.track.id === "ta")?.depth).toBe(2);
  });

  it("une mini-barre est à l'instant exact de son clip et se désigne au clic", () => {
    const seq = sequence();
    const rows = layoutRows(seq, {}, new Set(), { folders: buildFolders(seq), open: new Set() });
    const row = rows[0];
    const outer = row?.track.clips[0];
    const b = row?.minis?.bars.find((bar) => bar.clip.id === "b");
    if (!row || !outer || !b) throw new Error("ligne attendue");
    const rect = miniBarRect(row, outer, b, view);
    expect(rect?.x).toBe(100);
    expect(rect?.w).toBe(200);
    if (!rect) return;
    expect(hitMiniBar(rows, view, rect.x + 10, rect.y + rect.h / 2)?.clip.id).toBe("b");
    // En haut du clip (place du nom) : aucune mini-barre, le groupe se prend comme d'habitude.
    expect(hitMiniBar(rows, view, rect.x + 10, row.top + 4)).toBeNull();
  });

  it("choisir un enfant caché ailleurs ouvre ses dossiers, sauf si son groupe est choisi aussi", () => {
    const seq = sequence();
    const folders = buildFolders(seq);
    const hidden = hiddenTracks(folders, new Set());
    expect(foldersToOpen(seq, folders, hidden, ["a"]).sort()).toEqual(["tinner", "touter"]);
    expect(foldersToOpen(seq, folders, hidden, ["c"])).toEqual(["touter"]);
    expect(foldersToOpen(seq, folders, hidden, ["outer", "a", "c"])).toEqual([]);
    expect(foldersToOpen(seq, folders, hidden, ["free"])).toEqual([]);
  });
});

describe("dossiers ouverts (0.6.1)", () => {
  it("sont gardés par projet, sans toucher aux autres projets", () => {
    setFoldersOpen("p1", ["touter"], true);
    setFoldersOpen("p1", ["tinner"], true);
    setFoldersOpen("p1", ["touter"], false);
    expect(openFolders("p1")).toEqual(["tinner"]);
    expect(openFolders("p2")).toEqual([]);
    expect(openFolders(null)).toEqual([]);
  });
});
