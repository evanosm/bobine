import { describe, expect, it } from "vitest";
import type { Conversation } from "./conversation";
import { canResume, transcriptOffers, videoHintFor } from "./stepGroups";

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
