import { describe, expect, it } from "vitest";
import { advance, startState, stepNumber, type TourEvent, type TourState } from "./steps";

function play(state: TourState, events: TourEvent[]): TourState {
  return events.reduce(advance, state);
}

describe("découverte", () => {
  it("à la main : silences, Appliquer, annuler, rétablir, export", () => {
    let state = startState("manual");
    expect(state.step).toBe("silences");
    state = play(state, [{ type: "proposalShown" }]);
    expect(state.step).toBe("apply");
    state = play(state, [{ type: "proposalResolved", applied: true }]);
    expect(state.step).toBe("undo");
    state = play(state, [{ type: "undone" }, { type: "redone" }]);
    expect(state.step).toBe("export");
    expect(stepNumber(state)).toBe(3);
    expect(play(state, [{ type: "exported" }]).step).toBe("done");
  });

  it("avec l'agent : la demande, Appliquer, annuler, rétablir, puis l'export", () => {
    const state = play(startState("agent"), [
      { type: "proposalShown" },
      { type: "proposalResolved", applied: true },
      { type: "undone" },
      { type: "redone" },
    ]);
    expect(state.step).toBe("export");
  });

  it("une proposition annulée ramène à l'étape qui l'a produite", () => {
    const state = play(startState("manual"), [
      { type: "proposalShown" },
      { type: "proposalResolved", applied: false },
    ]);
    expect(state.step).toBe("silences");
  });

  it("refuser l'agent bascule sur le parcours à la main", () => {
    const state = advance(startState("agent"), { type: "manual" });
    expect(state).toEqual(startState("manual"));
  });

  it("un événement hors de son étape ne fait rien", () => {
    const state = startState("manual");
    expect(advance(state, { type: "exported" })).toBe(state);
    expect(advance(state, { type: "undone" })).toBe(state);
  });
});
