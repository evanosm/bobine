import { commands, type EffectAsk } from "../../bindings";
import i18n from "../../i18n";
import { tellWhenAway } from "../../lib/attention";
import { reportIpcError } from "../../lib/ipc";
import { createStore } from "../../lib/store";
import { cancelProposal, proposalStore } from "../../project/proposal";
import { selectionStore } from "../../state/selection";
import { loadUsage } from "../account/account";
import { showProposal } from "./agent";
import { isTaskFailure, taskFailureText } from "./aiTasks";
import { currentSkills } from "./skills";

/**
 * « Habiller la sélection » (lot E1, docs/ia/derush-et-effets-v1.md partie B) : la demande part en
 * tâche de fond (`propose_effect`), l'utilisateur continue de monter. À la fin, une PASTILLE
 * discrète sur la pilule de Bob, rien ne bouge dans la timeline. Au clic : `rebase_effect` rejoue
 * l'effet sur le projet actuel, puis l'aperçu en place avec Appliquer, Autre version, Annuler.
 */
export type StylePhase =
  /** Rien en cours : la pilule propose d'habiller la sélection s'il y a des clips choisis. */
  | "idle"
  | "working"
  /** Prêt, pas encore regardé : la pastille est sur la pilule. */
  | "ready"
  /** Rejoué sur le projet actuel, en aperçu sur la timeline. */
  | "preview"
  | "failed";

export type StyleState = {
  phase: StylePhase;
  /** Fenêtre de la demande ouverte au-dessus de la pilule. */
  open: boolean;
  prompt: string;
  premium: boolean;
  /** Dernière demande envoyée (« Autre version » la renvoie avec `variant` + 1). */
  ask: EffectAsk | null;
  /** Effet prêt (`EffectResult.id`), à rejouer par `rebase_effect`. */
  effect: string | null;
  message: string;
  credits: number | null;
  error: string | null;
};

const INITIAL: StyleState = {
  phase: "idle",
  open: false,
  prompt: "",
  premium: false,
  ask: null,
  effect: null,
  message: "",
  credits: null,
  error: null,
};

export const styleStore = createStore<StyleState>(INITIAL);

function patch(change: Partial<StyleState>): void {
  styleStore.set((s) => ({ ...s, ...change }));
}

export function setStyleOpen(open: boolean): void {
  patch({ open });
}

/** La demande que partirait le champ, sur les clips sélectionnés. */
export function styleAsk(state: StyleState, variant = 0): EffectAsk {
  return {
    prompt: state.prompt.trim(),
    clips: [...selectionStore.get().clips],
    variant,
    premium: state.premium,
    language: i18n.language,
    skills: currentSkills().map((s) => s.id),
  };
}

/** Envoie la demande (ou une autre version de la précédente) en tâche de fond. */
export async function sendStyle(ask: EffectAsk): Promise<void> {
  if (styleStore.get().phase === "working" || !ask.prompt || ask.clips.length === 0) return;
  patch({ phase: "working", open: false, ask, effect: null, message: "", error: null });
  try {
    const result = await commands.proposeEffect(ask);
    // Une autre demande a pu être lancée entre-temps (annulée puis relancée) : celle-ci est périmée.
    if (styleStore.get().ask !== ask) return;
    patch({
      phase: "ready",
      effect: result.id,
      message: result.message,
      credits: result.credits,
    });
    void tellWhenAway(i18n.t("styleSelection.ready"), result.message);
  } catch (error) {
    if (styleStore.get().ask !== ask) return;
    if (isTaskFailure(error) && error.code === "cancelled") patch({ phase: "idle" });
    else patch({ phase: "failed", error: taskFailureText(error, "effect") });
  } finally {
    void loadUsage();
  }
}

/** Fin de tâche annoncée par Rust (`AiTaskFinished`) : la pastille, même avant la réponse. */
export function effectFinished(effect: string | null, ok: boolean): void {
  const state = styleStore.get();
  if (state.phase === "working" && ok && effect) patch({ phase: "ready", effect });
}

export function cancelStyle(): void {
  if (styleStore.get().phase !== "working") return;
  void commands.cancelEffect().catch(reportIpcError);
}

/** Le clic sur la pastille : rejoue l'effet sur le projet actuel et le montre en aperçu. */
export async function previewStyle(): Promise<void> {
  const state = styleStore.get();
  if (state.phase !== "ready" || !state.effect) return;
  try {
    const proposal = await commands.rebaseEffect(state.effect);
    patch({ phase: "preview", open: false });
    showProposal({
      label: proposal.transaction.label || i18n.t("styleSelection.historyLabel"),
      list: proposal.transaction.commands,
      diff: proposal.diff,
      another: anotherStyle,
      onResolved: () => {
        // Appliquée ou annulée : la pilule revient au repos (« Autre version » relance avant).
        if (styleStore.get().phase === "preview") patch({ phase: "idle", effect: null });
      },
    });
  } catch (error) {
    patch({ phase: "failed", open: true, error: taskFailureText(error, "effect") });
  }
}

/** « Autre version » : la même demande, variante suivante, en tâche de fond. */
export function anotherStyle(): void {
  const { ask } = styleStore.get();
  if (!ask) return;
  const next = { ...ask, variant: ask.variant + 1 };
  // L'aperçu se ferme d'abord (hors de la phase `preview`, sa résolution ne touche à rien).
  patch({ phase: "idle" });
  if (proposalStore.get()) cancelProposal();
  void sendStyle(next);
}

/** Ferme l'échec (ou le résultat) sans rien appliquer. */
export function dismissStyle(): void {
  patch({ phase: "idle", effect: null, error: null, open: false });
}
