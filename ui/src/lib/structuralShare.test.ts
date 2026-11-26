import { describe, expect, it } from "vitest";
import { structuralShare } from "./structuralShare";

const project = () => ({
  name: "Projet",
  media: [{ id: "m1", path: "/a.mov" }],
  sequences: [
    {
      id: "s",
      tracks: [
        {
          id: "v1",
          clips: [
            { id: "c1", start: 0 },
            { id: "c2", start: 10 },
          ],
        },
        { id: "a1", clips: [{ id: "c1.a1", start: 0 }] },
      ],
    },
  ],
});

const clipOf = (p: ReturnType<typeof project>, track: number, clip: number) =>
  p.sequences[0]?.tracks[track]?.clips[clip];

describe("structuralShare", () => {
  it("returns the previous object when nothing changed", () => {
    const previous = project();
    expect(structuralShare(previous, project())).toBe(previous);
  });

  it("keeps the references of every unchanged part when one clip moves", () => {
    const previous = project();
    const next = project();
    const moved = clipOf(next, 0, 1);
    if (moved) moved.start = 20;
    const shared = structuralShare(previous, next);

    expect(shared).not.toBe(previous);
    expect(shared).toEqual(next);
    expect(shared.media).toBe(previous.media);
    expect(shared.sequences[0]?.tracks[1]).toBe(previous.sequences[0]?.tracks[1]);
    expect(clipOf(shared, 0, 0)).toBe(clipOf(previous, 0, 0));
    expect(clipOf(shared, 0, 1)).not.toBe(clipOf(previous, 0, 1));
  });

  it("sees added and removed items and keys", () => {
    const previous = project();
    const added = project();
    added.media.push({ id: "m2", path: "/b.mov" });
    expect(structuralShare(previous, added).media).toEqual(added.media);

    const removed: { name?: string } = project();
    delete removed.name;
    const shared = structuralShare<object>(previous, removed);
    expect(shared).toEqual(removed);
    expect("name" in shared).toBe(false);
  });

  it("takes the next value when a field changes type", () => {
    expect(structuralShare<unknown>({ a: [1] }, { a: null })).toEqual({ a: null });
    expect(structuralShare<unknown>(null, { a: 1 })).toEqual({ a: 1 });
  });
});
