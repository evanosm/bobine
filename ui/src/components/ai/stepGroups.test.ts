import { describe, expect, it } from "vitest";
import type { Conversation } from "./conversation";
import {
  canResume,
  FOLD_AFTER,
  foldSteps,
  groupSteps,
  transcriptOffers,
  videoHintFor,
} from "./stepGroups";

const ok = (tool: string) => ({ tool, ok: true });
const waiting = (tool: string) => ({ tool, ok: false, waiting: true });
const failed = (tool: string) => ({ tool, ok: false });

describe("regroupement des étapes de Bob", () => {
  it("met les étapes consécutives du même outil sur une ligne avec un compteur", () => {
    const steps = [ok("get_outline"), ...Array(5).fill(ok("get_transcript")), ok("cut_list")];
    expect(groupSteps(steps)).toEqual([
      { tool: "get_outline", count: 1, state: "ok" },
      { tool: "get_transcript", count: 5, state: "ok" },
      { tool: "cut_list", count: 1, state: "ok" },
    ]);
  });

  it("ne regroupe pas le même outil séparé par un autre", () => {
    const groups = groupSteps([ok("get_transcript"), ok("get_outline"), ok("get_transcript")]);
    expect(groups.map((g) => g.count)).toEqual([1, 1, 1]);
  });

  it("met à jour la dernière ligne en place quand une étape du même outil arrive", () => {
    const before = groupSteps([ok("get_outline"), ok("get_transcript")]);
    const after = groupSteps([ok("get_outline"), ok("get_transcript"), ok("get_transcript")]);
    expect(after).toHaveLength(before.length);
    expect(after.at(-1)?.count).toBe(2);
  });

  it("garde neutre un média pas encore transcrit, et rouge une vraie erreur", () => {
    expect(groupSteps([waiting("get_transcript")])[0]?.state).toBe("waiting");
    expect(groupSteps([ok("get_transcript"), waiting("get_transcript")])[0]?.state).toBe("waiting");
    expect(groupSteps([waiting("get_transcript"), failed("get_transcript")])[0]?.state).toBe(
      "failed",
    );
  });
});

describe("repli des étapes", () => {
  it("montre une liste courte telle quelle, sans résumé", () => {
    const steps = [ok("a"), ok("b"), ok("c")];
    expect(FOLD_AFTER).toBe(3);
    expect(foldSteps(steps, false)).toEqual({ summary: null, lines: groupSteps(steps) });
  });

  it("replie au-delà de trois lignes en un résumé qui compte toutes les étapes", () => {
    const steps = [ok("a"), ok("a"), ok("b"), ok("c"), ok("d"), ok("e"), ok("e")];
    expect(foldSteps(steps, false)).toEqual({ summary: 7, lines: [] });
  });

  it("déplie toutes les lignes au clic, le résumé reste pour replier", () => {
    const steps = [ok("a"), ok("b"), ok("c"), ok("d")];
    const folded = foldSteps(steps, true);
    expect(folded.summary).toBe(4);
    expect(folded.lines.map((g) => g.tool)).toEqual(["a", "b", "c", "d"]);
  });

  it("compte les lignes après regroupement : cinq lectures du même outil ne replient rien", () => {
    const steps = Array(5).fill(ok("get_transcript"));
    expect(foldSteps(steps, false).summary).toBeNull();
  });
});

describe("boutons « Transcrire »", () => {
  const names = (id: string) => `${id}.mp4`;

  it("suit l'état de la transcription de chaque média", () => {
    const offers = transcriptOffers(
      ["a", "b", "c", "d"],
      { b: { state: "running", progress: 0.4 }, c: { state: "ready" }, d: { state: "pending" } },
      names,
    );
    expect(offers.map((o) => [o.name, o.state])).toEqual([
      ["a.mp4", "todo"],
      ["b.mp4", "running"],
      ["c.mp4", "done"],
      ["d.mp4", "running"],
    ]);
  });

  it("propose de reprendre la demande seulement quand tout est transcrit, au dernier message, Bob libre", () => {
    const done = transcriptOffers(["a"], { a: { state: "ready" } }, names);
    const todo = transcriptOffers(["a"], {}, names);
    expect(canResume(done, true, false)).toBe(true);
    expect(canResume(todo, true, false)).toBe(false);
    expect(canResume(done, false, false)).toBe(false);
    expect(canResume(done, true, true)).toBe(false);
    expect(canResume([], true, false)).toBe(false);
  });
});

describe("rappel de l'accord vidéo", () => {
  const agent = (id: string, result: string): Conversation["messages"][number] => ({
    id,
    role: "agent",
    text: "",
    steps: [{ tool: "get_dossier", input: "{}", result, ok: false }],
    streaming: false,
    error: false,
    proposal: null,
  });
  const unavailable = "the video model is not available here: work from the local index";

  it("se montre une seule fois, sous le premier message où Bob a voulu regarder", () => {
    const conversation: Conversation = {
      id: "c",
      createdAt: 0,
      messages: [agent("a", "ok"), agent("b", unavailable), agent("c", unavailable)],
    };
    expect(videoHintFor(conversation)).toBe("b");
  });

  it("ne se montre pas si Bob n'a jamais eu besoin de la vidéo", () => {
    expect(videoHintFor({ id: "c", createdAt: 0, messages: [agent("a", "ok")] })).toBeNull();
  });
});
