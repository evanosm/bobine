import { describe, expect, it } from "vitest";
import fr from "../../locales/fr.json";

// Sources de l'UI en texte brut (Vite `?raw`), tests et types générés exclus.
const sources = import.meta.glob<string>(
  ["../**/*.{ts,tsx}", "!../**/*.test.{ts,tsx}", "!../bindings.ts"],
  { query: "?raw", import: "default", eager: true },
);
const text = Object.values(sources).join("\n");

/** Liste toutes les clés d'un objet de traduction, ex. "viewer.play". */
function keys(value: unknown, prefix = ""): string[] {
  if (typeof value !== "object" || value === null) return [prefix];
  return Object.entries(value).flatMap(([k, v]) => keys(v, prefix ? `${prefix}.${k}` : k));
}

/**
 * Clés calculées : un code, un nom de commande ou un id construit la clé à l'exécution (`tk()`).
 * Chaque préfixe dit d'où vient la variable ; une clé qui commence par l'un d'eux est exemptée.
 * Ajouter une exception demande de dire qui calcule la clé.
 */
const COMPUTED_PREFIXES = [
  // Nom d'une commande de `bindings.ts` (`ai/describe.ts`, `ai/commandTargets.ts`).
  "agentSummary.",
  // Codes d'erreur de la Command API et des tâches (`project/dispatch.ts`, `lib/ipc.ts`).
  "errors.",
  // Libellé d'un préréglage d'export : sa clé vient de Rust (`ExportPreset.label_key`).
  "export.presets.",
  // Code d'un réglage impossible renvoyé par Rust (`export/ExportColumn.tsx`).
  "export.issues.",
  // Domaine retiré renvoyé par la migration (`project/migrated.ts`).
  "removed.",
];

/** Préfixes des gabarits « `a.b.${x}` » trouvés dans les sources : la clé est calculée. */
const templatePrefixes = [...text.matchAll(/`([\w.]+)\$\{/g)].map((m) => m[1] ?? "");

function isUsed(key: string): boolean {
  if (text.includes(`"${key}"`) || text.includes(`'${key}'`) || text.includes(`\`${key}\``)) {
    return true;
  }
  if (COMPUTED_PREFIXES.some((p) => key.startsWith(p))) return true;
  if (templatePrefixes.some((p) => key.startsWith(p))) return true;
  // Aide d'un réglage : `<labelKey>Hint`, lue seulement si le libellé existe (`settings/PrefRows.tsx`).
  if (key.endsWith("Hint") && isUsed(key.slice(0, -4))) return true;
  // Pluriels i18next : `clé_one`, `clé_other`.
  const plural = key.match(/^(.*)_(zero|one|two|few|many|other)$/);
  return plural?.[1] ? isUsed(plural[1]) : false;
}

describe("clés de traduction", () => {
  it("n'ont aucune clé orpheline dans fr.json", () => {
    const orphans = keys(fr).filter((key) => !isUsed(key));
    expect(orphans).toEqual([]);
  });
});
