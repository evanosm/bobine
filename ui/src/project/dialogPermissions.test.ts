import { describe, expect, it } from "vitest";
import capability from "../../../crates/app/capabilities/default.json";

// Sources de l'UI en texte brut (Vite `?raw`), tests exclus.
const sources = import.meta.glob<string>(["../**/*.{ts,tsx}", "!../**/*.test.ts"], {
  query: "?raw",
  import: "default",
  eager: true,
});

describe("permissions des dialogues natifs", () => {
  it("autorise chaque fonction du dialogue Tauri utilisée par l'UI (sinon elle échoue en silence)", () => {
    const used = new Set<string>();
    for (const text of Object.values(sources)) {
      for (const match of text.matchAll(/import \{([^}]*)\} from "@tauri-apps\/plugin-dialog"/g)) {
        for (const name of (match[1] ?? "").split(",")) used.add(name.trim());
      }
    }
    expect(used.size).toBeGreaterThan(0);
    for (const name of used) {
      expect(capability.permissions, `dialog:allow-${name}`).toContain(`dialog:allow-${name}`);
    }
  });
});
