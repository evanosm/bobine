import { describe, expect, it } from "vitest";
import { resolveTheme } from "./theme";
import tokens from "./tokens.css?raw";

/** Valeur d'une variable dans le bloc du thème clair. */
function lightToken(name: string): string {
  // Tous les blocs du thème clair (il y en a plusieurs dans le fichier).
  const block = tokens
    .split(':root[data-theme="light"] {')
    .slice(1)
    .map((part) => part.split("\n}")[0] ?? "")
    .join("\n");
  const match = block.match(new RegExp(`${name}:\\s*([^;]+);`));
  return match?.[1]?.trim() ?? "";
}

/** Luminosité OKLCH en % d'une valeur `oklch(L% …)`. */
function lightness(value: string): number {
  return Number(value.match(/oklch\(([\d.]+)%/)?.[1] ?? Number.NaN);
}

describe("thème", () => {
  it("le thème du système suit la préférence de l'OS", () => {
    expect(resolveTheme("system", true)).toBe("light");
    expect(resolveTheme("system", false)).toBe("dark");
    expect(resolveTheme("light", false)).toBe("light");
  });

  it("le thème clair n'a aucune surface en blanc pur et garde fond < panneau < contrôle", () => {
    const levels = [
      "--color-bg",
      "--color-surface",
      "--color-surface-raised",
      "--color-overlay",
    ].map((name) => lightness(lightToken(name)));
    for (const l of levels) expect(l).toBeLessThan(99);
    const [bg = 0, surface = 0, raised = 0] = levels;
    expect(bg).toBeLessThan(surface);
    expect(surface).toBeLessThan(raised);
  });

  it("le texte du thème clair n'est jamais noir pur", () => {
    expect(lightness(lightToken("--color-fg"))).toBeGreaterThan(15);
  });
});

// Sources de l'UI en texte brut (Vite `?raw`), tests et tokens exclus.
const sources = import.meta.glob<string>(
  ["../**/*.{ts,tsx,css}", "!../**/*.test.ts", "!./tokens.css"],
  { query: "?raw", import: "default", eager: true },
);

/**
 * Fichiers qui utilisent encore une teinte brute (dette connue de l'audit du 2026-11-19, à
 * résorber) : la liste ne peut que raccourcir.
 */
const RAW_SHADES_DEBT = [
  "../components/ai/AgentCursor.tsx",
  "../components/ai/McpActivity.tsx",
  "../components/ai/ModelDialog.tsx",
  "../components/composition/CompositionDialog.tsx",
  "../components/inspector/TextInspector.tsx",
  "../components/timeline/ContextBar.tsx",
  "../components/timeline/TimelinePanel.tsx",
  "../components/timeline/TrackHeaders.tsx",
  "../components/ui/SlidingPill.tsx",
  "../components/viewer/SourceScrubber.tsx",
];

describe("design system", () => {
  it("aucun composant n'utilise une teinte brute neutral-* ou bobine-* (tokens sémantiques seulement)", () => {
    const raw =
      /\b(?:bg|text|border|ring|fill|stroke|from|to|via|outline|divide)-(?:neutral|bobine)-\d/;
    const offenders = Object.entries(sources)
      .filter(([path, text]) => !RAW_SHADES_DEBT.includes(path) && raw.test(text))
      .map(([path]) => path);
    expect(offenders).toEqual([]);
  });
});
