import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  dismiss,
  holdNotices,
  noticesStore,
  notify,
  pauseNotice,
  resumeNotice,
} from "./notifications";

describe("messages éphémères", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    // Fermer le message affiché montre le suivant de la file : vider jusqu'au bout.
    while (noticesStore.get()[0]) dismiss(noticesStore.get()[0]?.id ?? "");
    vi.useRealTimers();
  });

  it("une info disparaît seule après 5 s", () => {
    notify("info", "importé");
    vi.advanceTimersByTime(4900);
    expect(noticesStore.get()).toHaveLength(1);
    vi.advanceTimersByTime(200);
    expect(noticesStore.get()).toHaveLength(0);
  });

  it("une erreur reste au moins 10 s", () => {
    notify("error", "échec");
    vi.advanceTimersByTime(9000);
    expect(noticesStore.get()).toHaveLength(1);
    vi.advanceTimersByTime(1100);
    expect(noticesStore.get()).toHaveLength(0);
  });

  it("un message survolé ne disparaît pas, puis repart avec le temps qui lui restait", () => {
    notify("info", "importé");
    const id = noticesStore.get()[0]?.id ?? "";
    vi.advanceTimersByTime(1000);
    pauseNotice(id);
    vi.advanceTimersByTime(60_000);
    expect(noticesStore.get()).toHaveLength(1);
    resumeNotice(id);
    vi.advanceTimersByTime(3900);
    expect(noticesStore.get()).toHaveLength(1);
    vi.advanceTimersByTime(200);
    expect(noticesStore.get()).toHaveLength(0);
  });

  it("n'affiche qu'un message à la fois, les suivants attendent leur tour", () => {
    notify("info", "m1");
    notify("info", "m2");
    expect(noticesStore.get().map((n) => n.text)).toEqual(["m1"]);
    vi.advanceTimersByTime(5000);
    expect(noticesStore.get().map((n) => n.text)).toEqual(["m2"]);
  });

  it("garde au plus quatre messages en attente, les plus récents", () => {
    for (let i = 0; i < 7; i++) notify("info", `m${i}`);
    const shown: string[] = [];
    for (let i = 0; i < 6; i++) {
      shown.push(...noticesStore.get().map((n) => n.text));
      vi.advanceTimersByTime(5000);
    }
    expect(shown).toEqual(["m0", "m3", "m4", "m5", "m6"]);
  });

  it("une erreur passe devant le message affiché, qui revient ensuite", () => {
    notify("info", "astuce");
    notify("error", "échec");
    expect(noticesStore.get().map((n) => n.text)).toEqual(["échec"]);
    vi.advanceTimersByTime(10000);
    expect(noticesStore.get().map((n) => n.text)).toEqual(["astuce"]);
  });

  it("tant qu'une autre carte est en bas, les messages attendent, sauf une erreur", () => {
    notify("info", "astuce");
    holdNotices(true);
    expect(noticesStore.get()).toHaveLength(0);
    notify("info", "importé");
    expect(noticesStore.get()).toHaveLength(0);
    notify("error", "échec");
    expect(noticesStore.get().map((n) => n.text)).toEqual(["échec"]);
    vi.advanceTimersByTime(10_100);
    expect(noticesStore.get()).toHaveLength(0);
    holdNotices(false);
    expect(noticesStore.get().map((n) => n.text)).toEqual(["astuce"]);
  });
});
