import { afterEach, describe, expect, it, vi } from "vitest";
import {
  notifyThemeChanged,
  resolvedThemeStore,
  setTheme,
  themeVersionStore,
} from "../../styles/theme";
import { readPalette } from "./draw";

/** Faux `<html>` : les variables CSS se changent comme le ferait un thème. */
function fakeDocument() {
  const vars: Record<string, string> = {
    "--color-bg": "#111111",
    "--color-timeline-lane": "#222222",
  };
  vi.stubGlobal("document", { documentElement: { dataset: {}, style: {} } });
  vi.stubGlobal("window", { matchMedia: () => ({ matches: false }) });
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  vi.stubGlobal("getComputedStyle", () => ({
    getPropertyValue: (name: string) => vars[name] ?? "",
  }));
  return vars;
}

describe("couleurs de dessin et thème", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("un changement de thème fait relire les variables CSS aux dessins", () => {
    const vars = fakeDocument();
    const seen: string[] = [];
    const stop = themeVersionStore.subscribe(() => seen.push(readPalette().bg));
    expect(readPalette().bg).toBe("#111111");
    vars["--color-bg"] = "#eeeeee";
    setTheme(resolvedThemeStore.get() === "light" ? "dark" : "light");
    stop();
    expect(seen.at(-1)).toBe("#eeeeee");
  });

  it("un thème de plugin (tokens posés sans changer de mode) prévient aussi les dessins", () => {
    const vars = fakeDocument();
    const before = themeVersionStore.get();
    vars["--color-timeline-lane"] = "#abcdef";
    notifyThemeChanged();
    expect(themeVersionStore.get()).toBe(before + 1);
    expect(readPalette().lane).toBe("#abcdef");
  });
});
