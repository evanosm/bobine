import { describe, expect, it, vi } from "vitest";
import { listenSafe } from "./tauriEvent";

describe("listenSafe", () => {
  it("coupe l'écoute dès qu'elle arrive quand on se désabonne avant la réponse de listen", async () => {
    const stop = vi.fn();
    let resolve: (fn: () => void) => void = () => {};
    const off = listenSafe(() => new Promise((r) => (resolve = r)));
    off();
    resolve(stop);
    await Promise.resolve();
    expect(stop).toHaveBeenCalledTimes(1);
  });

  it("coupe l'écoute une seule fois même si on se désabonne deux fois", async () => {
    const stop = vi.fn();
    const off = listenSafe(() => Promise.resolve(stop));
    await Promise.resolve();
    off();
    off();
    expect(stop).toHaveBeenCalledTimes(1);
  });
});
