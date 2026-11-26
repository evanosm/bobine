import { beforeEach, describe, expect, it, vi } from "vitest";
import { reportError, resetReportedErrors } from "./ipc";
import { noticeLogStore } from "./notifications";

// Sources de l'UI en texte brut (Vite `?raw`), tests exclus.
const sources = import.meta.glob<string>(
  ["../**/*.{ts,tsx}", "!../**/*.test.{ts,tsx}", "!../bindings.ts"],
  {
    query: "?raw",
    import: "default",
    eager: true,
  },
);

/** Fins d'une chaîne `void commands.x(..).then(..)…` : parenthèses équilibrées, chaînes sautées. */
function chainEnd(text: string, from: number): number {
  let i = from;
  for (;;) {
    while (/\s/.test(text[i] ?? "")) i++;
    if (text[i] === "(") {
      i = closeParen(text, i) + 1;
      continue;
    }
    const link = /^\.(then|finally|catch)\s*\(/.exec(text.slice(i));
    if (!link) return i;
    i = closeParen(text, i + link[0].length - 1) + 1;
  }
}

function closeParen(text: string, start: number): number {
  let depth = 0;
  for (let k = start; k < text.length; k++) {
    const c = text[k];
    if (c === "/" && text[k + 1] === "/") {
      while (text[k] !== "\n") k++;
    } else if (c === '"' || c === "'" || c === "`") {
      for (k++; k < text.length && text[k] !== c; k++) if (text[k] === "\\") k++;
    } else if (c === "(") depth++;
    else if (c === ")" && --depth === 0) return k;
  }
  throw new Error("parenthèse non fermée");
}

/** Fichiers d'un autre chantier (project/{playhead,useProject,dispatch,files}, PropField, GraphEditor) : à passer par `.catch` aussi. */
const PENDING = ["project/playhead.ts", "PropField.tsx", "GraphEditor.tsx"];

describe("appels IPC sans résultat attendu", () => {
  it("chaque `void commands.x()` gère son rejet (.catch)", () => {
    const missing: string[] = [];
    for (const [file, text] of Object.entries(sources)) {
      if (PENDING.some((p) => file.endsWith(p))) continue;
      for (const m of text.matchAll(/void commands\.\w+/g)) {
        const end = chainEnd(text, (m.index ?? 0) + m[0].length);
        if (!text.slice(m.index, end).includes(".catch(")) {
          const line = text.slice(0, m.index).split("\n").length;
          missing.push(`${file}:${line}`);
        }
      }
    }
    expect(missing).toEqual([]);
  });
});

describe("reportError", () => {
  beforeEach(() => {
    resetReportedErrors();
    noticeLogStore.set([]);
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  it("annonce une erreur une seule fois quand elle se répète", () => {
    reportError(new Error("boum"));
    reportError(new Error("boum"));
    expect(noticeLogStore.get()).toHaveLength(1);
  });

  it("annonce séparément deux erreurs différentes", () => {
    reportError(new Error("a"));
    reportError(new Error("b"));
    expect(noticeLogStore.get()).toHaveLength(2);
  });
});
