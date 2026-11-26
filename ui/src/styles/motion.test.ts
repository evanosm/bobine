import { describe, expect, it } from "vitest";
import { syncPlayingClass } from "../project/playhead";
import { DUR, EASE_OUT } from "./motion";
import { SPRING, type SpringName, springDurationMs, springLinear } from "./springs";

/**
 * Règles de mouvement de V0 (knowledge/12, « Tokens ») vérifiées sur les sources : on ne peut
 * pas mesurer une animation dans les tests (pas de navigateur), mais on peut garantir que les
 * règles CSS qui les coupent sont là et que rien ne les contourne.
 */
// Sources de l'UI en texte brut (Vite `?raw`), tests exclus.
const sources = import.meta.glob<string>(["../**/*.{ts,tsx,css}", "!../**/*.test.ts"], {
  query: "?raw",
  import: "default",
  eager: true,
});
const tokens = sources["./tokens.css"] ?? "";
const index = sources["./index.css"] ?? "";
const css = `${tokens}
${index}`;
const app = sources["../App.tsx"] ?? "";
if (!tokens || !index || !app) throw new Error("sources CSS ou App.tsx introuvables");

/** Contenu d'un bloc `@media …{ … }` (accolades équilibrées). */
function mediaBlocks(text: string, query: string): string[] {
  const blocks: string[] = [];
  let from = 0;
  for (;;) {
    const at = text.indexOf(query, from);
    if (at < 0) return blocks;
    const open = text.indexOf("{", at);
    let depth = 0;
    let end = open;
    for (; end < text.length; end++) {
      if (text[end] === "{") depth++;
      if (text[end] === "}") depth--;
      if (depth === 0) break;
    }
    blocks.push(text.slice(open + 1, end));
    from = end;
  }
}

describe("tokens de mouvement", () => {
  it("définissent les durées et la courbe du brief", () => {
    expect(tokens).toMatch(/--dur-instant:\s*0ms/);
    expect(tokens).toMatch(/--dur-fast:\s*120ms/);
    expect(tokens).toMatch(/--dur-base:\s*200ms/);
    expect(tokens).toMatch(/--dur-slow:\s*280ms/);
    expect(tokens).toMatch(/--ease-out:\s*cubic-bezier\(0\.23, 1, 0\.32, 1\)/);
  });

  it("côté motion (JS), les constantes égalent les durées et la courbe de tokens.css", () => {
    for (const [name, seconds] of Object.entries(DUR)) {
      expect(tokens).toMatch(new RegExp(`--dur-${name}:\\s*${Math.round(seconds * 1000)}ms`));
    }
    expect(tokens).toContain(`--ease-out: cubic-bezier(${EASE_OUT.join(", ")})`);
  });

  it("les ressorts CSS (linear) sont la même courbe que ceux de motion", () => {
    // Biome replie `linear(…)` sur plusieurs lignes : comparaison sans les blancs.
    const flat = tokens.replace(/\s+/g, "");
    for (const name of Object.keys(SPRING) as SpringName[]) {
      expect(tokens).toContain(`--dur-spring-${name}: ${springDurationMs(name)}ms;`);
      expect(flat).toContain(`--spring-${name}:${springLinear(name).replace(/\s+/g, "")};`);
    }
  });

  it("le ressort des panneaux ne dépasse pas sa cible et reste sous 300 ms", () => {
    const linear = springLinear("panel");
    const values = linear.slice("linear(".length, -1).split(", ").map(Number);
    expect(Math.max(...values)).toBeLessThanOrEqual(1);
    expect(springDurationMs("panel")).toBeLessThanOrEqual(300);
  });

  it("définissent les espacements, cibles et tailles de texte du brief", () => {
    expect(tokens).toMatch(/--spacing:\s*4px/);
    expect(tokens).toMatch(/--spacing-panel:\s*20px/);
    expect(tokens).toMatch(/--spacing-target-sm:\s*28px/);
    expect(tokens).toMatch(/--spacing-target:\s*32px/);
    expect(tokens).toMatch(/--spacing-target-lg:\s*40px/);
    expect(tokens).toMatch(/--spacing-rail:\s*48px/);
    for (const size of ["12px", "14px", "17px", "20px", "24px"]) expect(tokens).toContain(size);
  });

  it("avec prefers-reduced-motion, aucune animation hors opacité", () => {
    const blocks = mediaBlocks(css, "@media (prefers-reduced-motion: reduce)");
    const global = blocks.find((b) => /^\s*\*,/.test(b.trim()) || b.includes("*,"));
    expect(global, "bloc global `*` sous prefers-reduced-motion").toBeDefined();
    // Les transitions ne gardent que l'opacité ; les animations CSS sont arrêtées.
    expect(global).toMatch(/transition-property:\s*opacity\s*!important/);
    expect(global).toMatch(/animation:\s*none\s*!important/);
  });

  it("motion (JS) suit le réglage de l'OS : transform coupé, opacité gardée", () => {
    expect(app).toContain('reducedMotion="user"');
    expect(app).toContain("LazyMotion");
  });

  it("jamais d'ease-in dans l'UI", () => {
    expect(Object.keys(sources).length).toBeGreaterThan(50);
    for (const [file, text] of Object.entries(sources)) {
      expect(/ease-in(?!-out)\b|ease-in-out|easeIn/.test(text), file).toBe(false);
    }
  });

  it("jamais d'animation de layout (width, height, top, left) : transform et opacité seulement", () => {
    for (const [file, text] of Object.entries(sources)) {
      expect(/transition-all|transition-\[(width|height|left|top)/.test(text), file).toBe(false);
    }
  });
});

describe("réflexes natifs (refonte UI)", () => {
  it("un bouton s'enfonce à scale(0.97) en 100 ms, sauf onglets, segmentés, menus, interrupteurs", () => {
    expect(tokens).toMatch(/--dur-press:\s*100ms/);
    expect(index).toMatch(/transition-duration:\s*var\(--dur-press\)/);
    const rule = index.slice(index.indexOf("button:not("));
    for (const role of ["tab", "radio", "menuitem", "switch"]) {
      expect(rule.slice(0, rule.indexOf("{"))).toContain(`[role="${role}"]`);
    }
    expect(rule).toMatch(/scale:\s*0\.97/);
  });

  it("le curseur n'est jamais la main sur un bouton d'app", () => {
    for (const [file, text] of Object.entries(sources)) {
      expect(text.includes("cursor-pointer"), file).toBe(false);
    }
  });

  it("l'interface ne se sélectionne pas, sauf champs, contenu éditable et `.selectable`", () => {
    expect(index).toMatch(/body\s*{[^}]*user-select:\s*none/);
    expect(index).toMatch(
      /\[contenteditable\]:not\(\[contenteditable="false"\]\),\s*\.selectable\s*{\s*user-select:\s*text/,
    );
    expect(index).toMatch(/-webkit-user-drag:\s*none/);
    expect(index).toMatch(/overscroll-behavior:\s*none/);
  });

  it("le menu du navigateur est bloqué dès le démarrage", () => {
    expect(sources["../main.tsx"]).toContain("blockBrowserContextMenu(document");
  });
});

describe("pendant la lecture (body.playing)", () => {
  it("le CSS coupe flou et animations décoratives", () => {
    const rule = css.slice(css.indexOf("body.playing *"));
    expect(rule).toMatch(/backdrop-filter:\s*none\s*!important/);
    expect(rule).toMatch(/animation:\s*none\s*!important/);
  });

  it("un voile qui ne s'efface que par son animation reste transparent quand la lecture la coupe", () => {
    const at = index.indexOf(".composition-veil {");
    expect(at).toBeGreaterThanOrEqual(0);
    const block = index.slice(at, index.indexOf("}", at));
    expect(block).toMatch(/opacity:\s*0;/);
  });

  it("la classe suit l'état de lecture", () => {
    const classes = new Set<string>();
    const target = {
      classList: {
        contains: (c: string) => classes.has(c),
        toggle: (c: string, on?: boolean) => {
          if (on) classes.add(c);
          else classes.delete(c);
          return !!on;
        },
      } as unknown as DOMTokenList,
    };
    syncPlayingClass(target, true);
    expect(classes.has("playing")).toBe(true);
    syncPlayingClass(target, false);
    expect(classes.has("playing")).toBe(false);
  });
});
