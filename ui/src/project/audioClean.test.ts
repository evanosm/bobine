import { beforeEach, describe, expect, it, vi } from "vitest";

const ipc = vi.hoisted(() => ({
  setCleanVoiceBypass: vi.fn(async (_held: boolean) => {}),
  dispatch: vi.fn(async () => {}),
}));
vi.mock("../bindings", () => ({ commands: ipc, events: {} }));

import { holdRawVoice, rawVoiceStore } from "./audioClean";

describe("avant / après du nettoyage de la voix", () => {
  beforeEach(() => {
    holdRawVoice(false);
    ipc.setCleanVoiceBypass.mockClear();
    ipc.dispatch.mockClear();
  });

  it("tenir le bouton coupe le nettoyage à l'écoute, le relâcher le remet", () => {
    holdRawVoice(true);
    expect(rawVoiceStore.get()).toBe(true);
    holdRawVoice(false);
    expect(rawVoiceStore.get()).toBe(false);
    expect(ipc.setCleanVoiceBypass.mock.calls).toEqual([[true], [false]]);
  });

  it("un appui répété (touche maintenue) n'envoie qu'un message", () => {
    holdRawVoice(true);
    holdRawVoice(true);
    holdRawVoice(true);
    expect(ipc.setCleanVoiceBypass).toHaveBeenCalledTimes(1);
  });

  it("n'écrit rien dans l'historique ni dans le projet", () => {
    holdRawVoice(true);
    holdRawVoice(false);
    expect(ipc.dispatch).not.toHaveBeenCalled();
  });
});
