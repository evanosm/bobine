import { beforeEach, describe, expect, it, vi } from "vitest";

const transcribeMedia = vi.hoisted(() => vi.fn(() => Promise.resolve()));
vi.mock("../../bindings", () => ({ commands: { transcribeMedia } }));

import { startTranscription } from "./models";

describe("lancement de la transcription", () => {
  beforeEach(() => transcribeMedia.mockClear());

  it("envoie aucune langue en mode Automatique", async () => {
    await startTranscription("m1", "whisper_small", null);
    expect(transcribeMedia).toHaveBeenCalledWith("m1", "whisper_small", null);
  });

  it("envoie la langue choisie", async () => {
    await startTranscription("m1", "whisper_small", "fr");
    expect(transcribeMedia).toHaveBeenCalledWith("m1", "whisper_small", "fr");
  });
});
