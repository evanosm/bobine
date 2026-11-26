import type { PrefDef } from "../prefs";

/** Réglages du domaine `agent` (voir `../prefs.ts`). */
export const AGENT_PREFS: readonly PrefDef[] = [
  {
    // Pour les habitués : la proposition de Bob s'applique seule (un Ctrl+Z la défait).
    key: "agent.applyWithoutPreview",
    section: "agent",
    level: "expert",
    labelKey: "prefs.agent.applyWithoutPreview",
    type: "boolean",
    default: false,
  },
  {
    key: "agent.previewInViewer",
    section: "agent",
    level: "advanced",
    labelKey: "prefs.agent.previewInViewer",
    type: "boolean",
    default: false,
  },
  {
    key: "agent.showCursor",
    section: "agent",
    level: "advanced",
    labelKey: "prefs.agent.showCursor",
    type: "boolean",
    default: true,
  },
  {
    key: "agent.tips",
    section: "agent",
    level: "advanced",
    labelKey: "prefs.agent.tips",
    type: "boolean",
    default: true,
  },
];
