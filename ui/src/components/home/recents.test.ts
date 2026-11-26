import { describe, expect, it, vi } from "vitest";

vi.mock("../../bindings", () => ({ commands: {}, events: {} }));

import {
  emptyRecents,
  MAX_RECENTS,
  parseRecents,
  projectName,
  type RecentProject,
  withoutRecent,
  withRecent,
} from "./recents";
import { hideSplash } from "./splash";

function recent(path: string): RecentProject {
  return {
    path,
    name: projectName(path),
    openedAt: "2026-11-18T10:00:00.000Z",
    durationSeconds: 60,
    width: 1920,
    height: 1080,
    fps: { num: 30, den: 1 },
    thumbnail: null,
  };
}

describe("projets récents (écran d'accueil, V1)", () => {
  it("le dernier ouvert passe en tête, sans doublon (casse et séparateurs ignorés)", () => {
    let file = withRecent(emptyRecents(), recent("C:\\Films\\A.bobine"));
    file = withRecent(file, recent("C:\\Films\\B.bobine"));
    file = withRecent(file, recent("c:/films/a.bobine"));
    expect(file.projects.map((p) => p.path)).toEqual(["c:/films/a.bobine", "C:\\Films\\B.bobine"]);
  });

  it("la liste est bornée", () => {
    let file = emptyRecents();
    for (let i = 0; i < MAX_RECENTS + 5; i++) file = withRecent(file, recent(`/p/${i}.bobine`));
    expect(file.projects).toHaveLength(MAX_RECENTS);
    expect(file.projects[0]?.path).toBe(`/p/${MAX_RECENTS + 4}.bobine`);
  });

  it("« Retirer de la liste » ne garde que les autres", () => {
    const file = withRecent(withRecent(emptyRecents(), recent("/a.bobine")), recent("/b.bobine"));
    expect(withoutRecent(file, "/a.bobine").projects.map((p) => p.name)).toEqual(["b"]);
  });

  it("un fichier abîmé ou absent donne une liste vide, jamais un crash", () => {
    expect(parseRecents(null)).toEqual(emptyRecents());
    expect(parseRecents("{pas du json")).toEqual(emptyRecents());
    const mixed = JSON.stringify({ projects: [recent("/a.bobine"), { path: 3 }], whatsNew: 1 });
    const parsed = parseRecents(mixed);
    expect(parsed.projects).toHaveLength(1);
    expect(parsed.whatsNew).toBeNull();
  });
});

describe("logo de lancement", () => {
  it("disparaît en fondu à ui:ready puis quitte la page", () => {
    vi.useFakeTimers();
    const classes = new Set<string>();
    let removed = false;
    const splash = {
      classList: { add: (c: string) => classes.add(c) },
      remove: () => {
        removed = true;
      },
    };
    const doc = { getElementById: () => splash } as unknown as Document;
    hideSplash(doc);
    expect(classes.has("hidden")).toBe(true);
    expect(removed).toBe(false);
    vi.advanceTimersByTime(300);
    expect(removed).toBe(true);
    vi.useRealTimers();
  });
});
