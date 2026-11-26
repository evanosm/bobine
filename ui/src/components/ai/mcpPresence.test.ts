import { afterEach, describe, expect, it, vi } from "vitest";
import { MCP_IDLE_HIDE_MS } from "./cursor";
import { markMcpActivity, mcpWorkingStore } from "./mcpPresence";

describe("un client MCP au travail", () => {
  afterEach(() => vi.useRealTimers());

  it("allume le contour de la fenêtre tant qu'il agit, puis l'éteint sans nouvelle activité", () => {
    vi.useFakeTimers();
    markMcpActivity("Claude Code");
    expect(mcpWorkingStore.get()).toEqual({ name: "Claude Code" });
    vi.advanceTimersByTime(MCP_IDLE_HIDE_MS - 1);
    markMcpActivity("Claude Code");
    vi.advanceTimersByTime(MCP_IDLE_HIDE_MS - 1);
    expect(mcpWorkingStore.get()).not.toBeNull();
    vi.advanceTimersByTime(1);
    expect(mcpWorkingStore.get()).toBeNull();
  });
});
