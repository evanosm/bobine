import type { PrefDef } from "../prefs";

/** Réglages du domaine `agent` (voir `../prefs.ts`). */
export const AGENT_PREFS: readonly PrefDef[] = [
  {
    // Pour les habitués : la proposition de Bob s'applique seule (un Ctrl+Z la défait).
    key: "agent.applyWithoutPreview",
    section: "agent",
    group: "agent",
    level: "expert",
    labelKey: "prefs.agent.applyWithoutPreview",
    type: "boolean",
    default: false,
  },
  {
    key: "agent.previewInViewer",
    section: "agent",
    group: "agent",
    level: "advanced",
    labelKey: "prefs.agent.previewInViewer",
    type: "boolean",
    default: false,
  },
  {
    key: "agent.showCursor",
    section: "agent",
    group: "agent",
    level: "advanced",
    labelKey: "prefs.agent.showCursor",
    type: "boolean",
    default: true,
  },
];
