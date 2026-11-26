import { describe, expect, it } from "vitest";
import type { Project } from "../../bindings";
import { MAX_PER_SECTION, mediaResults } from "./projectSearch";

function projectWith(paths: string[]): Project {
  return {
    media: paths.map((path, i) => ({ id: `m${i}`, path, fingerprint: "x" })),
  } as unknown as Project;
}

describe("recherche de médias dans la palette", () => {
  it("trouve un média par une partie de son nom, sans tenir compte des accents", () => {
    const project = projectWith(["/rushes/Entrevue été.mp4", "/rushes/plage.mov"]);
    expect(mediaResults(project, "ete").map((r) => r.label)).toEqual(["Entrevue été.mp4"]);
  });

  it("classe d'abord les noms qui commencent par la recherche", () => {
    const project = projectWith(["/a/ma plage.mp4", "/a/plage.mp4"]);
    expect(mediaResults(project, "plage")[0]?.label).toBe("plage.mp4");
  });

  it("ne rend rien pour une recherche vide ou sans projet", () => {
    expect(mediaResults(null, "a")).toEqual([]);
    expect(mediaResults(projectWith(["/a/b.mp4"]), "  ")).toEqual([]);
  });

  it("limite chaque section à cinq résultats", () => {
    const project = projectWith(Array.from({ length: 12 }, (_, i) => `/a/prise ${i}.mp4`));
    expect(mediaResults(project, "prise")).toHaveLength(MAX_PER_SECTION);
  });
});
