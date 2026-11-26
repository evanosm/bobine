/**
 * Étapes de la découverte (V9, knowledge/12) : trois actions réelles sur un rush,
 * chacune franchie par ce que fait l'utilisateur, jamais par un bouton « Suivant ».
 *
 * - Avec l'agent : demander « supprime les silences », Appliquer,
 *   Ctrl+Z puis Ctrl+Maj+Z, exporter en Shorts.
 * - Sans l'agent (release sans IA, ou refusé) : supprimer les silences, Appliquer, Ctrl+Z puis
 *   Ctrl+Maj+Z, exporter en Shorts.
 *
 * Logique PURE (testée) : `advance` reçoit un événement et rend l'étape suivante.
 */
export type TourPath = "agent" | "manual";

export type TourStep = "agent" | "silences" | "apply" | "undo" | "redo" | "export" | "done";

export type TourState = {
  step: TourStep;
  path: TourPath;
  /** Étape qui a produit la proposition affichée (`apply`) : on y revient si elle est annulée. */
  from: TourStep | null;
};

export type TourEvent =
  | { type: "proposalShown" }
  | { type: "proposalResolved"; applied: boolean }
  | { type: "undone" }
  | { type: "redone" }
  | { type: "exported" }
  | { type: "manual" };

/** Étapes qui demandent une action produisant une proposition (aperçu, Appliquer). */
const PROPOSING: TourStep[] = ["agent", "silences"];

export function startState(path: TourPath): TourState {
  return { step: path === "agent" ? "agent" : "silences", path, from: null };
}

export function advance(state: TourState, event: TourEvent): TourState {
  const { step } = state;
  switch (event.type) {
    case "manual":
      // L'utilisateur refuse l'agent : même parcours, à la main.
      return step === "agent" ? startState("manual") : state;
    case "proposalShown":
      return PROPOSING.includes(step) ? { ...state, step: "apply", from: step } : state;
    case "proposalResolved":
      if (step !== "apply") return state;
      if (!event.applied) return { ...state, step: state.from ?? "silences", from: null };
      return { ...state, step: "undo" };
    case "undone":
      return step === "undo" ? { ...state, step: "redo" } : state;
    case "redone":
      return step === "redo" ? { ...state, step: "export", from: null } : state;
    case "exported":
      return step === "export" ? { ...state, step: "done" } : state;
  }
}

/** Numéro affiché (« 1 sur 3 ») : les trois actions de knowledge/12. */
export function stepNumber(state: TourState): 1 | 2 | 3 {
  const { step, path } = state;
  if (step === "export" || step === "done") return 3;
  if (step === "undo" || step === "redo") return 2;
  if (path === "agent" && step === "apply") return 2;
  return 1;
}
