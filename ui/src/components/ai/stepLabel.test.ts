import { beforeAll, describe, expect, it } from "vitest";
import i18n from "../../i18n";
import { type ChatMessage, withProgress } from "./conversation";
import { elapsedText, runningDetail, runningLabel } from "./stepLabel";

const names = (id: string) => (id === "m1" ? "interview.mp4" : null);
const label = (tool: string, input: unknown) =>
  runningLabel({ tool, input: JSON.stringify(input) }, names);

describe("libellé de l'étape en cours", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("fr");
  });

  it("nomme le média analysé, lu ou regardé", () => {
    expect(label("get_outline", { media: "m1" })).toBe("Bob analyse interview.mp4…");
    expect(label("get_transcript", { media: "m1" })).toBe(
      "Bob lit la transcription de interview.mp4…",
    );
    expect(label("look_media", { media: "m1", frames: [1, 2] })).toBe(
      "Bob regarde 2 images de interview.mp4…",
    );
  });

  it("compte 4 images quand Bob ne les précise pas", () => {
    expect(label("look_media", { media: "m1" })).toBe("Bob regarde 4 images de interview.mp4…");
  });

  it("dit ce que fait un préréglage de visages ou de suivi", () => {
    expect(label("apply_preset", { preset: "layout.reframe" })).toBe("Bob cherche les visages…");
    expect(label("apply_preset", { preset: "track" })).toBe("Bob suit la zone…");
    expect(label("apply_preset", { preset: "fade.in" })).toBe("Bob prépare l'animation…");
  });

  it("dit que Bob dessine une illustration", () => {
    expect(label("draw", { svg: "<svg/>" })).toBe("Bob dessine une illustration…");
  });

  it("dit ce que Bob cherche en ligne, puis qu'il pose le média", () => {
    expect(label("find_media", { query: "paris rooftops", kind: "photo" })).toBe(
      "Bob cherche « paris rooftops » en ligne…",
    );
    expect(label("use_media", { id: "pexels-photo-1", at_f: 10 })).toBe(
      "Bob télécharge et pose le média…",
    );
  });

  it("regarde le montage sans média", () => {
    expect(label("look_sequence", {})).toBe("Bob regarde le montage…");
  });

  it("retombe sur le libellé de l'étape, sans jamais montrer le nom de l'outil", () => {
    expect(label("get_outline", { media: "inconnu" })).toBe("Bob lit le sommaire du média…");
    expect(label("outil_nouveau", {})).toBe("Bob regarde le projet…");
    expect(runningLabel({ tool: "get_transcript", input: "pas du json" }, names)).toBe(
      "Bob lit la transcription…",
    );
  });

  it("montre l'avancement s'il est connu, sinon le temps écoulé après 3 s", () => {
    expect(runningDetail(0.4, 10_000)).toBe("40 %");
    expect(runningDetail(null, 2_000)).toBeNull();
    expect(runningDetail(null, 12_400)).toBe("12 s");
    expect(elapsedText(65_000)).toBe("1 min 05 s");
  });
});

describe("étape en cours dans le message de Bob", () => {
  const empty: Extract<ChatMessage, { role: "agent" }> = {
    id: "a",
    role: "agent",
    text: "",
    steps: [],
    streaming: true,
    error: false,
    proposal: null,
  };
  const started = withProgress(
    empty,
    { type: "step_started", tool: "get_outline", input: '{"media":"m1"}', targets: [] },
    1000,
  );

  it("est posée au démarrage de l'outil, avec l'heure", () => {
    expect(started.running).toEqual({
      tool: "get_outline",
      input: '{"media":"m1"}',
      startedAt: 1000,
    });
  });

  it("reçoit l'avancement, sauf s'il est inconnu", () => {
    const half = withProgress(started, { type: "step_progress", fraction: 0.5 }, 2000);
    expect(half.running?.progress).toBe(0.5);
    expect(withProgress(half, { type: "step_progress", fraction: null }, 3000)).toBe(half);
  });

  it("est effacée par l'étape terminée, qui garde l'état « pas encore transcrit »", () => {
    const done = withProgress(
      started,
      {
        type: "step",
        tool: "get_outline",
        input: "{}",
        result: "",
        ok: false,
        waiting: true,
        targets: [],
      },
      2000,
    );
    expect(done.running).toBeUndefined();
    expect(done.steps).toEqual([
      { tool: "get_outline", input: "{}", result: "", ok: false, waiting: true },
    ]);
  });

  it("est effacée par un texte ou un nouvel essai", () => {
    expect(
      withProgress(started, { type: "text", text: "Je regarde." }, 2000).running,
    ).toBeUndefined();
    expect(withProgress(started, { type: "retry", error: "x" }, 2000).running).toBeUndefined();
  });
});
