import type { PrefDef } from "../prefs";

/** Réglages du domaine `agent` (voir `../prefs.ts`). */
export const AGENT_PREFS: readonly PrefDef[] = [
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
